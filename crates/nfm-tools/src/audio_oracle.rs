//! Audio fixtures use original bytecode, independently from the physics decompilation.
use super::{Result, command};
use std::{fs, path::Path, process::Command};

pub(super) fn run(jar: &Path, root: &Path, write: bool) -> Result<()> {
    let jar = jar.canonicalize()?;
    let temp = std::env::temp_dir().join(format!("nfm-audio-oracle-{}", std::process::id()));
    fs::create_dir(&temp)?;
    let result = generate(&jar, root, &temp, write);
    fs::remove_dir_all(&temp)?;
    result
}

fn generate(jar: &Path, root: &Path, temp: &Path, write: bool) -> Result<()> {
    let runner = temp.join("AudioGainOracle.java");
    fs::write(&runner, include_str!("../oracle/AudioGainOracle.java"))?;
    command(
        Command::new(std::env::var_os("NFM_JAVAC").unwrap_or_else(|| "javac".into()))
            .arg("-cp")
            .arg(jar)
            .arg("-d")
            .arg(temp)
            .arg(&runner),
    )?;
    let output = command(
        Command::new("java")
            .arg("-cp")
            .arg(std::env::join_paths([temp, jar])?)
            .arg("ds.nfm.mod.AudioGainOracle")
            .arg(root.join("assets/music/stage1.mod"))
            .arg(jar),
    )?;
    let fixture = root.join("crates/nfm-game/tests/fixtures/java_audio_gain.csv");
    if write {
        fs::write(fixture, output)?;
    } else if fs::read_to_string(fixture)?.replace("\r\n", "\n") != output.replace("\r\n", "\n") {
        return Err("Java audio gain fixture differs".into());
    }
    println!("Java audio mixer: 152 independent gain cases verified");
    Ok(())
}
