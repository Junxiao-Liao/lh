use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = env::var("CARGO_MANIFEST_DIR")?;
    let compiler_directory = Path::new(&manifest).join("src/extensions/scheme/compiler");
    // compile_r7rs prepends the compiler prelude itself; passing it again would
    // duplicate the prelude and break macro expansion.
    let source = fs::read(compiler_directory.join("compile.scm"))?;

    let output = Path::new(&env::var("OUT_DIR")?).join("compiler.bc");
    let mut target = fs::File::create(&output)?;
    stak_compiler::compile_r7rs(source.as_slice(), &mut target)?;

    println!(
        "cargo:rustc-env=COMPILER_BYTECODE_FILE={}",
        output.display()
    );
    println!("cargo:rerun-if-changed=src/extensions/scheme/compiler/compile.scm");
    Ok(())
}
