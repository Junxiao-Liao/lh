use std::{
    fs, io,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use rust_i18n::t;
use serde_json::{Map, Value as Json, json};

use crate::{
    extensions::strings::{EFFECT_EXEC_OUTPUT_FILE, EFFECT_EXEC_TYPE, EFFECT_FAILED},
    project_state::{StagingDirectory, current_user_state_roots, session_output_file},
    session_events::ToolProgress,
    tools::{
        Action, CommandAction, CommandEnvironment, DEFAULT_OUTPUT_LIMITS, DEFAULT_TIMEOUT_SECONDS,
        ExecutionLocation, RawExit, RawRun, RunCommandSpec, RunProgramSpec, run_command,
        run_program,
    },
};

use super::effect::EffectContext;

const MAX_PROGRAM_TIMEOUT_SECONDS: u64 = 120;
const MAX_OUTPUT_FILE_BYTES: u64 = 1024 * 1024;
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
    spool_path: PathBuf,
    progress: ToolProgress,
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
    let surroundings = RunSurroundings {
        interrupt: Arc::clone(&context.interrupt),
        spool_path: session_output_file(
            &context.workspace_root,
            &context.session_id,
            &format!("ext-exec-{}.log", context.call_entry.0),
        ),
        progress: context.progress.clone(),
    };
    tokio::task::spawn_blocking(move || planned.run(surroundings))
        .await
        .map_err(|error| exec_failed(&error))?
}

impl PlannedCommand {
    fn display(&self) -> String {
        match &self.program {
            HostProgram::Shell(command) => command.clone(),
            HostProgram::Program { program, args, .. } => display_argv(program, args),
        }
    }

    fn run(self, surroundings: RunSurroundings) -> Result<Json, String> {
        let RunSurroundings {
            interrupt,
            spool_path,
            progress,
        } = surroundings;
        let progress = Arc::new(move |tail: &str| progress.progress(tail));
        match self.program {
            HostProgram::Shell(command) => {
                Ok(Json::Object(describe_run(&run_command(RunCommandSpec {
                    command: &command,
                    working_directory: &self.working_directory,
                    timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
                    interrupt: &interrupt,
                    spool_path: &spool_path,
                    limits: DEFAULT_OUTPUT_LIMITS,
                    environment: CommandEnvironment::Minimal,
                    progress,
                }))))
            }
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
                let mut fields = describe_run(&run_program(RunProgramSpec {
                    program: &program,
                    args: &args,
                    working_directory: &self.working_directory,
                    timeout: Duration::from_secs(timeout_secs),
                    interrupt: &interrupt,
                    spool_path: &spool_path,
                    limits: DEFAULT_OUTPUT_LIMITS,
                    environment: CommandEnvironment::Minimal,
                    progress,
                }));
                if let Some(output_file) = output_file {
                    fields.extend(
                        read_output_file(&output_file.path).map_err(|error| exec_failed(&error))?,
                    );
                }
                Ok(Json::Object(fields))
            }
        }
    }
}

fn describe_run(run: &RawRun) -> Map<String, Json> {
    let exit_code = match run.exit {
        RawExit::Exited { code } => code,
        _ => -1,
    };
    Map::from_iter([
        ("exit_code".to_owned(), json!(exit_code)),
        (
            "output".to_owned(),
            json!(String::from_utf8_lossy(run.tail.window())),
        ),
    ])
}

fn read_output_file(path: &Path) -> io::Result<Vec<(String, Json)>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let size = file.metadata()?.len();
    let mut content = Vec::new();
    file.take(MAX_OUTPUT_FILE_BYTES).read_to_end(&mut content)?;
    Ok(vec![
        (
            "output_file_content".to_owned(),
            json!(String::from_utf8_lossy(&content)),
        ),
        (
            "output_file_truncated".to_owned(),
            json!(size > MAX_OUTPUT_FILE_BYTES),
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
        .map_or(DEFAULT_TIMEOUT_SECONDS, |secs| {
            secs.clamp(1, MAX_PROGRAM_TIMEOUT_SECONDS)
        });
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

fn display_argv(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(quote_display_token)
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_display_token(token: &str) -> String {
    if !token.is_empty()
        && token.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':' | b'=' | b'@')
        })
    {
        return token.to_owned();
    }
    format!("'{}'", token.replace('\'', "'\"'\"'"))
}
