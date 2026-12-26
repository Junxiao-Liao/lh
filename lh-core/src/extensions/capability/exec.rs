use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use rust_i18n::t;
use serde_json::{Map, Value as Json, json};

use tokio_util::sync::CancellationToken;

use crate::{
    extensions::strings::{EFFECT_EXEC_OUTPUT_FILE, EFFECT_EXEC_TYPE, EFFECT_FAILED},
    project_state::{StagingDirectory, current_user_state_roots},
    session_events::ToolProgress,
    tools::{
        Action, CommandAction, CommandEnvironment, DEFAULT_OUTPUT_LIMITS, ExecutionLocation,
        OutputSpool, RawExit, RawRun, RunCommandSpec, RunProgramSpec, program_command_line,
        run_command, run_program,
    },
};

use super::effect::EffectContext;

const DEFAULT_TIMEOUT_SECONDS: u64 = 600;
const MAX_OUTPUT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_EXTENSION_LENGTH: usize = 16;
const OUTPUT_FILE_PLACEHOLDER: &str = "{{output_file}}";

struct OutputFile {
    path: PathBuf,
    _staging: StagingDirectory,
}

enum HostProgram {
    Shell(String),
    Program {
        program: String,
        args: Vec<String>,
        timeout_secs: u64,
        output_file: Option<OutputFile>,
    },
}

struct PlannedCommand {
    program: HostProgram,
    working_directory: PathBuf,
}

struct RunSurroundings {
    interrupt: Arc<AtomicBool>,
    cancel: CancellationToken,
    spool_path: PathBuf,
    progress: ToolProgress,
}

struct FinishedCommand {
    fields: Map<String, Json>,
    spool: Option<OutputSpool>,
}

pub(super) async fn execute_command(
    context: &EffectContext<'_>,
    items: &[Json],
) -> Result<Json, String> {
    let planned = match items.first() {
        Some(Json::String(command)) => PlannedCommand {
            program: HostProgram::Shell(command.clone()),
            working_directory: context.workspace_root.clone(),
        },
        Some(Json::Object(spec)) => plan_program(spec, &context.workspace_root)?,
        _ => return Err(t!(EFFECT_EXEC_TYPE).to_string()),
    };
    context
        .authorize(&Action::Command(CommandAction {
            command: planned.display(),
            working_directory: planned.working_directory.clone(),
            location: ExecutionLocation::Host,
        }))
        .await?;
    let saved_output = context.new_saved_output("exec");
    let surroundings = RunSurroundings {
        interrupt: Arc::clone(&context.interrupt),
        cancel: context.cancel.clone(),
        spool_path: saved_output.path.clone(),
        progress: context.progress.clone(),
    };
    let FinishedCommand { mut fields, spool } =
        tokio::task::spawn_blocking(move || planned.run(surroundings))
            .await
            .map_err(|error| exec_failed(&error))?
            .map_err(|error| exec_failed(&error))?;
    if let Some(spool) = spool {
        let path = context.record_saved_output(saved_output, spool).await?;
        fields.insert("output_file".to_owned(), json!(path));
    }
    Ok(Json::Object(fields))
}

impl PlannedCommand {
    fn display(&self) -> String {
        match &self.program {
            HostProgram::Shell(command) => command.clone(),
            HostProgram::Program { program, args, .. } => program_command_line(program, args),
        }
    }

    fn run(self, surroundings: RunSurroundings) -> io::Result<FinishedCommand> {
        let RunSurroundings {
            interrupt,
            cancel,
            spool_path,
            progress,
        } = surroundings;
        let progress = Arc::new(move |tail: &str| progress.progress(tail));
        match self.program {
            HostProgram::Shell(command) => describe_run(
                run_command(RunCommandSpec {
                    command: &command,
                    working_directory: &self.working_directory,
                    timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
                    interrupt: &interrupt,
                    cancel: &cancel,
                    spool_path: &spool_path,
                    limits: DEFAULT_OUTPUT_LIMITS,
                    environment: CommandEnvironment::Minimal,
                    progress,
                }),
                &spool_path,
            ),
            HostProgram::Program {
                program,
                args,
                timeout_secs,
                output_file,
            } => {
                let args = match &output_file {
                    Some(output_file) => insert_output_path(&args, &output_file.path),
                    None => args,
                };
                let mut finished = describe_run(
                    run_program(RunProgramSpec {
                        program: &program,
                        args: &args,
                        working_directory: &self.working_directory,
                        timeout: Duration::from_secs(timeout_secs),
                        interrupt: &interrupt,
                        cancel: &cancel,
                        spool_path: &spool_path,
                        limits: DEFAULT_OUTPUT_LIMITS,
                        environment: CommandEnvironment::Minimal,
                        progress,
                    }),
                    &spool_path,
                )?;
                if let Some(output_file) = output_file {
                    finished.fields.extend(read_output_file(&output_file.path)?);
                }
                Ok(finished)
            }
        }
    }
}

fn describe_run(run: RawRun, spool_path: &Path) -> io::Result<FinishedCommand> {
    let RawRun {
        tail,
        exit,
        mut spool,
        ..
    } = run;
    let (exit_code, timed_out) = match exit {
        RawExit::Exited { code } => (code, false),
        RawExit::TimedOut { .. } => (-1, true),
        RawExit::SpawnFailed { source } => return Err(source),
        RawExit::Interrupted { .. } | RawExit::Signaled { .. } | RawExit::Unobserved => (-1, false),
    };
    let output = match &mut spool {
        Some(spool) => {
            spool.finalize()?;
            read_beginning(fs::File::open(spool_path)?)?
        }
        None => tail.window().to_vec(),
    };
    Ok(FinishedCommand {
        fields: Map::from_iter([
            ("exit_code".to_owned(), json!(exit_code)),
            ("timed_out".to_owned(), json!(timed_out)),
            ("output".to_owned(), json!(String::from_utf8_lossy(&output))),
            (
                "truncated".to_owned(),
                json!(tail.total_bytes() > output.len() as u64),
            ),
            ("total_bytes".to_owned(), json!(tail.total_bytes())),
        ]),
        spool,
    })
}

fn read_beginning(file: fs::File) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    file.take(MAX_OUTPUT_BYTES).read_to_end(&mut content)?;
    Ok(content)
}

fn read_output_file(path: &Path) -> io::Result<Vec<(String, Json)>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let size = file.metadata()?.len();
    let content = read_beginning(file)?;
    Ok(vec![
        (
            "output_file_content".to_owned(),
            json!(String::from_utf8_lossy(&content)),
        ),
        (
            "output_file_truncated".to_owned(),
            json!(size > MAX_OUTPUT_BYTES),
        ),
    ])
}

fn plan_program(spec: &Map<String, Json>, workspace_root: &Path) -> Result<PlannedCommand, String> {
    let program = spec
        .get("program")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| t!(EFFECT_EXEC_TYPE).to_string())?
        .to_owned();
    let args: Vec<String> = match spec.get("args") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(list)) => list
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| t!(EFFECT_EXEC_TYPE).to_string())
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(t!(EFFECT_EXEC_TYPE).to_string()),
    };
    let timeout_secs = spec
        .get("timeout_secs")
        .or_else(|| spec.get("timeout_seconds"))
        .and_then(Json::as_u64)
        .map_or(DEFAULT_TIMEOUT_SECONDS, |secs| secs.max(1));
    let working_directory = spec.get("cwd").and_then(Json::as_str).map_or_else(
        || workspace_root.to_path_buf(),
        |path| workspace_root.join(path),
    );
    let output_file = spec
        .get("output_file_extension")
        .filter(|extension| !extension.is_null())
        .map(|extension| create_output_file(extension, &args))
        .transpose()?;
    Ok(PlannedCommand {
        program: HostProgram::Program {
            program,
            args,
            timeout_secs,
            output_file,
        },
        working_directory,
    })
}

fn create_output_file(extension: &Json, args: &[String]) -> Result<OutputFile, String> {
    let extension = extension
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= MAX_EXTENSION_LENGTH)
        .filter(|text| text.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .filter(|_| args.iter().any(|arg| arg.contains(OUTPUT_FILE_PLACEHOLDER)))
        .ok_or_else(|| {
            t!(
                EFFECT_EXEC_OUTPUT_FILE,
                placeholder = OUTPUT_FILE_PLACEHOLDER
            )
            .to_string()
        })?;
    let staging = StagingDirectory::create(&current_user_state_roots().staging_dir())
        .map_err(|error| exec_failed(&error))?;
    Ok(OutputFile {
        path: staging.path().join(format!("output.{extension}")),
        _staging: staging,
    })
}

fn insert_output_path(args: &[String], path: &Path) -> Vec<String> {
    let path = path.to_string_lossy();
    args.iter()
        .map(|arg| arg.replace(OUTPUT_FILE_PLACEHOLDER, &path))
        .collect()
}

fn exec_failed(error: &impl ToString) -> String {
    t!(EFFECT_FAILED, name = "exec", detail = error.to_string()).to_string()
}
