//! Project development tools: reference fixtures, simulation and native links.
mod ai_evaluation;
mod audio_oracle;
#[cfg(target_os = "linux")]
mod wifi_direct_probe;
use std::fmt::Write as _;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
const REFERENCE: &str = "f0874f99c6630085da1d57a51874f68a712a8908";
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(clap::Parser)]
#[command(
    version,
    about = "Validate reference fixtures and evaluate game simulations"
)]
struct Arguments {
    #[command(subcommand)]
    action: Action,
}
#[derive(clap::Subcommand)]
enum Action {
    /// Exercise owned native Wi-Fi Direct discovery/formation from a TOML file.
    #[cfg(target_os = "linux")]
    WifiDirectProbe { config: PathBuf },
    /// Run real AI simulations from a suite file; write a TOML report to stdout.
    AiEval { config: PathBuf },
    /// Verify audio gain fixtures against independently pinned original bytecode.
    AudioOracle {
        jar: PathBuf,
        #[arg(long)]
        write: bool,
    },
    /// Compare Java results with checked-in fixtures.
    Oracle {
        reference: Option<PathBuf>,
        /// Replace fixtures (requires an explicit reference directory).
        #[arg(long, requires = "reference")]
        write: bool,
    },
}
fn main() -> Result<()> {
    use clap::Parser;
    let action = Arguments::parse().action;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (reference, write) = match action {
        #[cfg(target_os = "linux")]
        Action::WifiDirectProbe { config } => return wifi_direct_probe::run(&config),
        Action::AiEval { config } => return ai_evaluation::run(&config),
        Action::AudioOracle { jar, write } => return audio_oracle::run(&jar, &root, write),
        Action::Oracle { reference, write } => (reference, write),
    };
    let source = reference.unwrap_or_else(|| root.join("reference/multiplayer-java"));
    let head = command(
        Command::new("git")
            .arg("-C")
            .arg(&source)
            .args(["rev-parse", "HEAD"]),
    )?;
    if head.trim() != REFERENCE {
        return Err(format!("reference must be pinned at {REFERENCE}").into());
    }
    command(Command::new("git").arg("-C").arg(&source).args([
        "diff",
        "--quiet",
        "--",
        "Mad.java",
        "Medium.java",
        "CarDefine.java",
        "Trackers.java",
        "ContO.java",
        "Wheels.java",
    ]))?;
    let temporary = std::env::temp_dir().join(format!("nfm-oracle-{}", std::process::id()));
    fs::create_dir(&temporary)?;
    let result = generate(&source, &temporary, &root, write);
    if result.is_ok() {
        fs::remove_dir_all(&temporary)?;
    } else {
        eprintln!("Oracle work files retained at {}", temporary.display());
    }
    result
}
fn between<'a>(source: &'a str, start: &str, end: &str) -> Result<&'a str> {
    let from = source
        .find(start)
        .ok_or_else(|| format!("missing source marker {start}"))?;
    let to = source[from..]
        .find(end)
        .ok_or_else(|| format!("missing source marker {end}"))?;
    Ok(&source[from..from + to])
}
fn generate(source: &Path, temp: &Path, root: &Path, write: bool) -> Result<()> {
    let mad = fs::read_to_string(source.join("Mad.java"))?;
    let header = between(&mad, "import java.awt.Color;", "    public Mad(")?;
    let constructor = between(&mad, "    public Mad(", "    public void reseto(")?;
    // The driving oracle isolates movement: damage is independently covered below.
    // Power is held constant each tick, so stunt rewards and menu/record/UI state
    // do not contaminate the motion comparison.
    let drive = between(&mad, "    public void drive(", "        if (this.hitmag >=")?;
    let damage = between(&mad, "    public int regy(", "    public void colide(")?;
    let collision = between(&mad, "    public void colide(", "    public void rot(")?;
    let tail = &mad[mad
        .find("    public void rot(")
        .ok_or("missing rotation methods")?..];
    let stunts = between(
        &mad,
        "        if (!this.mtouch) {",
        "        if (this.im == this.xt.im) {",
    )?;
    let walls = between(
        &mad,
        "                    if (trackers.zy[n53] == -90",
        "                    if (trackers.zy[n53] != 0 &&",
    )?;
    // Movement uses no mesh; the damage runner supplies a controlled mesh fixture.
    let predicates = race_predicates(&mad)?;
    fs::write(
        temp.join("Mad.java"),
        format!(
            "{header}{constructor}{drive}    }}\nvoid sourceStunts(Control control, ContO contO, CheckPoints checkPoints) {{\n{stunts}}}\nvoid sourceWall(Control control, ContO contO, Trackers trackers, int n56, float[] array, float[] array2, float[] array3, boolean b3) {{ int n53=0; boolean b2=false; boolean[] array7=new boolean[4];\n{walls}}}\n{predicates}{damage}{collision}{tail}"
        ),
    )?;
    traced_drive(temp, drive)?;
    fs::copy(source.join("Trackers.java"), temp.join("Trackers.java"))?;
    car_spec(source, temp)?;
    medium(source, temp)?;
    model_source(source, temp)?;
    let acceleration = between(
        &mad,
        "                float power = this.power;",
        "                if (this.loop == -1",
    )?;
    fs::write(
        temp.join("AccelerationOracle.java"),
        include_str!("../oracle/AccelerationOracle.java").replace("@@ACCELERATION@@", acceleration),
    )?;
    write_runners(temp)?;
    let mut javac = Command::new(std::env::var_os("NFM_JAVAC").unwrap_or_else(|| "javac".into()));
    for entry in fs::read_dir(temp)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "java") {
            javac.arg(path);
        }
    }
    command(&mut javac)?;
    verify_cases(temp, root, write)
}

/// Observation-only subclass; each insertion must name one pinned source boundary.
fn traced_drive(temp: &Path, drive: &str) -> Result<()> {
    let mut traced = drive.to_owned();
    for (marker, stage) in [
        ("        int n22 = 1;", "free"),
        ("        int n40 = 0;", "collision"),
        ("        int n102 = 0;", "projected"),
        ("        if (n40 == 4) {", "aligned"),
        (
            "        if (Math.abs(this.speed) > 10.0f || !this.mtouch) {",
            "reconstructed",
        ),
    ] {
        if traced.matches(marker).count() != 1 {
            return Err(format!("ambiguous trace boundary {marker}").into());
        }
        let points = if stage == "reconstructed" {
            "null"
        } else {
            "new float[][]{array,array3,array2}"
        };
        traced = traced.replace(
            marker,
            &format!(
                "        LandingStepRunner.sample(\"{stage}\",this,contO,{points});\n{marker}"
            ),
        );
    }
    fs::write(
        temp.join("TracedMad.java"),
        format!(
            "class TracedMad extends Mad {{ TracedMad(CarDefine cd,Medium medium) {{super(cd,medium,new Record(),new xtGraphics(),0);}}\n{traced} }}\n}}\n"
        ),
    )?;
    Ok(())
}

fn verify_cases(temp: &Path, root: &Path, write: bool) -> Result<()> {
    let model_path = root.join("assets/models/2000tornados.rad");
    let model_path = model_path.to_str().ok_or("invalid model path")?;
    let model_directory = root.join("assets/models");
    let model_directory = model_directory.to_str().ok_or("invalid model directory")?;
    let cases = [
        ("AccelerationOracle", None, "acceleration"),
        ("Runner", None, "drive"),
        ("Runner", Some("ramp"), "ramp"),
        ("Runner", Some("wall"), "wall"),
        ("Runner", Some("air"), "air"),
        ("Runner", Some("rear"), "rear_landing"),
        ("Runner", Some("kick:6"), "rough_small_kick6"),
        ("Runner", Some("kick:12"), "rough_small_kick12"),
        ("LandingSweepRunner", None, "landing_contact_sweep"),
        ("LandingStepRunner", Some(model_path), "landing_steps"),
        (
            "LandingTimingSweepRunner",
            Some(model_path),
            "landing_timing_sweep",
        ),
        (
            "LandingManifestationRunner",
            Some(model_path),
            "landing_manifestation",
        ),
        ("RampStepRunner", Some(model_path), "ramp_steps"),
        ("DirtRampStepRunner", Some(model_path), "dirt_ramp_steps"),
        ("LandingPhaseRunner", None, "landing_contact_phase"),
        ("FinitePatchRunner", None, "finite_raised_patch"),
        ("ContactDirectionRunner", None, "contact_direction"),
        ("PartialSupportRunner", None, "partial_support"),
        ("GroundSnapRunner", None, "ground_snap"),
        ("BehaviorPolicyRunner", None, "behavior_policy"),
        ("BodyFollowRunner", None, "body_follow"),
        ("ContactSkinRunner", None, "contact_skin"),
        ("FreeRotationRunner", None, "free_rotation"),
        ("RecoveryRunner", None, "recovery_momentum"),
        ("RecoveryRunner", Some("release"), "recovery_release"),
        (
            "LandingMatrixRunner",
            Some(model_directory),
            "landing_matrix",
        ),
        ("RandomRunner", None, "random"),
        ("DamageRunner", None, "damage"),
        ("DamageRunner", Some("wear"), "damage_wear"),
        ("CollisionRunner", None, "collision"),
        ("TrigRunner", None, "trig"),
        ("CarStatsRunner", None, "car_stats"),
        ("CustomCarRunner", None, "custom_car"),
        ("PileRunner", None, "pile"),
        ("TransformRunner", None, "transform"),
        ("RulesRunner", None, "rules"),
        ("ModelRunner", Some(model_path), "model"),
        ("MixedCollisionRunner", None, "mixed_collision"),
        ("BranchRunner", None, "branches"),
        ("BranchRunner", Some("distance"), "collision_distance"),
        ("StuntRunner", None, "stunts"),
        ("WallRunner", None, "wall_contacts"),
        ("WallMotionRunner", None, "wall_motion"),
        ("HalfpipeSeamRunner", None, "halfpipe_seam"),
        ("HalfpipeSeamRunner", Some("along"), "halfpipe_seam_along"),
        ("Runner", Some("rough:3:0"), "rough3_tornado"),
        ("Runner", Some("rough:4:0"), "rough4_tornado"),
        ("Runner", Some("rough:3:8"), "rough3_slot8"),
        ("Runner", Some("rough:4:8"), "rough4_slot8"),
        ("Runner", Some("rough:3:11"), "rough3_slot11"),
        ("Runner", Some("rough:4:11"), "rough4_slot11"),
        ("Runner", Some("landing:0:20"), "landing_pitch20"),
        ("Runner", Some("landing:0:45"), "landing_pitch45"),
        ("Runner", Some("landing:20:0"), "landing_roll20"),
        ("Runner", Some("drop:0:0"), "drop_upright"),
        ("Runner", Some("drop:0:20"), "drop_pitch20"),
        ("Runner", Some("drop:0:60"), "drop_pitch60"),
        ("Runner", Some("drop:0:120"), "drop_pitch120"),
        ("Runner", Some("drop:0:180"), "drop_inverted"),
        ("Runner", Some("drop:40:20"), "drop_combined"),
        ("Runner", Some("drop:90:0"), "drop_side"),
        ("Runner", Some("drop:150:20"), "drop_inverted_combined"),
    ];
    for (class, arg, name) in cases {
        verify_case(temp, root, write, (class, arg.into_iter().collect(), name))?;
    }
    verify_car_contact_episodes(temp, root, write, model_directory)?;
    verify_case(
        temp,
        root,
        write,
        (
            "LandingManifestationRunner",
            vec![model_path, "timeline"],
            "landing_manifestation_timelines",
        ),
    )?;
    verify_landing_phases(temp, root, write, model_path)?;
    verify_candidate_cases(temp, root, write)
}

fn verify_car_contact_episodes(temp: &Path, root: &Path, write: bool, models: &str) -> Result<()> {
    for (name, arguments) in [
        ("car_contact_episode", vec![models]),
        ("car_contact_damage", vec![models, "damage"]),
        (
            "car_contact_separating",
            vec![models, "damage", "separating"],
        ),
    ] {
        verify_case(
            temp,
            root,
            write,
            ("CarContactEpisodeRunner", arguments, name),
        )?;
    }
    Ok(())
}

fn verify_landing_phases(temp: &Path, root: &Path, write: bool, model_path: &str) -> Result<()> {
    for (name, parameters) in [
        ("landing_high_fall_steps", vec!["220", "282", "63"]),
        (
            "landing_vertical_touchdown_steps",
            vec!["272", "210", "4", "0", "-91", "37", "0", "1", "-4.5"],
        ),
        (
            "landing_floor_projection_steps",
            vec!["100", "0", "6", "-30", "0", "20"],
        ),
        (
            "landing_staggered_floor_steps",
            vec!["10", "0", "8", "-30", "0", "20"],
        ),
        (
            "landing_staggered_large_fall_steps",
            vec!["125", "240", "12", "0", "55", "22"],
        ),
        (
            "landing_near_flat_contrast_steps",
            vec!["125", "240", "12", "0", "5", "6"],
        ),
        (
            "landing_steep_contrast_steps",
            vec!["125", "240", "12", "0", "55", "6"],
        ),
        (
            "landing_long_rebound_steps",
            vec!["125", "240", "21", "20", "65", "75", "0", "0", "30"],
        ),
        (
            "landing_held_down_large_fall_steps",
            vec!["125", "240", "12", "0", "55", "22", "0", "18"],
        ),
        (
            "landing_slope_steps",
            vec!["80", "120", "12", "40", "25", "75", "3"],
        ),
        (
            "free_fall_origin_steps",
            vec!["0", "0", "6", "0", "-60", "20000"],
        ),
    ] {
        let arguments = std::iter::once(model_path).chain(parameters).collect();
        verify_case(temp, root, write, ("LandingStepRunner", arguments, name))?;
    }
    verify_visual_landings(temp, root, write, model_path)
}

fn verify_native_phase_landings(
    temp: &Path,
    root: &Path,
    write: bool,
    model_path: &str,
) -> Result<()> {
    for gap in ["96", "101", "102"] {
        let visual_name = format!("landing_native_phase_gap{gap}_visual");
        verify_case(
            temp,
            root,
            write,
            (
                "LandingVisualRunner",
                vec![
                    model_path, "60", "240", "21", "40", "25", gap, "0", "0", "30",
                ],
                &visual_name,
            ),
        )?;
        if gap != "96" {
            let phase_name = format!("landing_native_phase_gap{gap}_steps");
            verify_case(
                temp,
                root,
                write,
                (
                    "LandingStepRunner",
                    vec![
                        model_path, "60", "240", "12", "40", "25", gap, "0", "0", "30",
                    ],
                    &phase_name,
                ),
            )?;
        }
    }
    Ok(())
}

fn verify_visual_landings(temp: &Path, root: &Path, write: bool, model_path: &str) -> Result<()> {
    for (name, roll, pitch, gap, spread) in [
        ("landing_near_flat_contrast_visual", "0", "5", "6", "0"),
        ("landing_steep_contrast_visual", "0", "55", "6", "0"),
        ("landing_uniform_combined_visual", "20", "65", "75", "0"),
        ("landing_long_rebound_visual", "20", "65", "75", "30"),
    ] {
        verify_case(
            temp,
            root,
            write,
            (
                "LandingVisualRunner",
                vec![
                    model_path, "125", "240", "21", roll, pitch, gap, "0", "0", spread,
                ],
                name,
            ),
        )?;
    }
    verify_native_phase_landings(temp, root, write, model_path)?;
    for (name, lift) in [
        ("landing_handoff_control_visual", "0"),
        ("landing_handoff_raised_visual", "70"),
    ] {
        verify_case(
            temp,
            root,
            write,
            (
                "LandingVisualRunner",
                vec![
                    model_path, "125", "240", "21", "20", "65", "75", "0", "0", "30", lift,
                ],
                name,
            ),
        )?;
    }
    for (name, spread) in [
        ("split_contact_equal_rotation", "0"),
        ("split_contact_weak_rotation", "0.01141357421875"),
    ] {
        verify_case(
            temp,
            root,
            write,
            (
                "LandingVisualRunner",
                vec![
                    model_path,
                    "-28.1762237548828125",
                    "240",
                    "8",
                    "0",
                    "5",
                    "20000",
                    "0",
                    "0",
                    spread,
                ],
                name,
            ),
        )?;
    }
    Ok(())
}

fn verify_candidate_cases(temp: &Path, root: &Path, write: bool) -> Result<()> {
    for name in [
        "skin",
        "departure",
        "support",
        "stale",
        "weak_zero",
        "weak_small",
        "weak_medium",
        "handoff",
        "rest_follow",
        "wrap_follow",
        "snap_follow",
        "states",
    ] {
        verify_case(
            temp,
            root,
            write,
            (
                "CandidateRepairRunner",
                vec![name],
                &format!("candidate_{name}"),
            ),
        )?;
    }
    Ok(())
}

fn verify_case(
    temp: &Path,
    root: &Path,
    write: bool,
    (class, args, name): (&str, Vec<&str>, &str),
) -> Result<()> {
    let mut java = Command::new("java");
    java.arg("-cp").arg(temp).arg(class).args(args);
    let output = command(&mut java)?.replace("\r\n", "\n");
    let path = root.join(format!("crates/nfm-sim/tests/fixtures/{name}.csv"));
    if write {
        fs::write(path, &output)?;
    } else if fs::read_to_string(path)? != output {
        return Err(format!(
            "{name} fixture differs; inspect reference and regenerate deliberately with --write"
        )
        .into());
    }
    println!(
        "{name}: {} Java reference cases verified",
        output.lines().count()
    );
    Ok(())
}

fn race_predicates(mad: &str) -> Result<String> {
    let mut predicates = String::new();
    for (name, marker, index) in [
        (
            "testCheckpointZ",
            "if (Math.abs(contO.z - checkPoints.z[n121])",
            "n121",
        ),
        (
            "testCheckpointX",
            "if (Math.abs(contO.x - checkPoints.x[n121])",
            "n121",
        ),
        (
            "testRepairZ",
            "if (Math.abs(contO.z - checkPoints.fz[n123])",
            "n123",
        ),
        (
            "testRepairX",
            "if (Math.abs(contO.x - checkPoints.fx[n123])",
            "n123",
        ),
    ] {
        let from = mad.find(marker).ok_or("missing race predicate")? + 4;
        let end = mad[from..].find(") {").ok_or("missing predicate end")? + from;
        writeln!(
            predicates,
            "boolean {name}(ContO contO,CheckPoints checkPoints) {{int {index}=0;int n119=1;return {};}}",
            &mad[from..end]
        )?;
    }
    Ok(predicates)
}
#[allow(
    clippy::too_many_lines,
    reason = "Flat table of independent embedded Java oracle runners"
)]
fn write_runners(temp: &Path) -> Result<()> {
    let templates = [
        ("RulesRunner", include_str!("../oracle/RulesRunner.java")),
        (
            "FinitePatchRunner",
            include_str!("../oracle/FinitePatchRunner.java"),
        ),
        (
            "ContactDirectionRunner",
            include_str!("../oracle/ContactDirectionRunner.java"),
        ),
        (
            "PartialSupportRunner",
            include_str!("../oracle/PartialSupportRunner.java"),
        ),
        (
            "GroundSnapRunner",
            include_str!("../oracle/GroundSnapRunner.java"),
        ),
        (
            "BodyFollowRunner",
            include_str!("../oracle/BodyFollowRunner.java"),
        ),
        (
            "BehaviorPolicyRunner",
            include_str!("../oracle/BehaviorPolicyRunner.java"),
        ),
        (
            "CandidateRepairRunner",
            include_str!("../oracle/CandidateRepairRunner.java"),
        ),
        (
            "ContactSkinRunner",
            include_str!("../oracle/ContactSkinRunner.java"),
        ),
        (
            "FreeRotationRunner",
            include_str!("../oracle/FreeRotationRunner.java"),
        ),
        (
            "RecoveryRunner",
            include_str!("../oracle/RecoveryRunner.java"),
        ),
        ("Stubs", include_str!("../oracle/Stubs.java")),
        ("Runner", include_str!("../oracle/Runner.java")),
        (
            "LandingSweepRunner",
            include_str!("../oracle/LandingSweepRunner.java"),
        ),
        ("BranchRunner", include_str!("../oracle/BranchRunner.java")),
        ("StuntRunner", include_str!("../oracle/StuntRunner.java")),
        ("WallRunner", include_str!("../oracle/WallRunner.java")),
        (
            "WallMotionRunner",
            include_str!("../oracle/WallMotionRunner.java"),
        ),
        (
            "HalfpipeSeamRunner",
            include_str!("../oracle/HalfpipeSeamRunner.java"),
        ),
        (
            "CarContactEpisodeRunner",
            include_str!("../oracle/CarContactEpisodeRunner.java"),
        ),
        ("DamageRunner", include_str!("../oracle/DamageRunner.java")),
        (
            "CollisionRunner",
            include_str!("../oracle/CollisionRunner.java"),
        ),
        ("RandomRunner", include_str!("../oracle/RandomRunner.java")),
        (
            "CustomCarRunner",
            include_str!("../oracle/CustomCarRunner.java"),
        ),
        (
            "CarStatsRunner",
            include_str!("../oracle/CarStatsRunner.java"),
        ),
        (
            "MixedCollisionRunner",
            include_str!("../oracle/MixedCollisionRunner.java"),
        ),
        ("TrigRunner", include_str!("../oracle/TrigRunner.java")),
        (
            "LandingPhaseRunner",
            include_str!("../oracle/LandingPhaseRunner.java"),
        ),
        (
            "LandingMatrixRunner",
            include_str!("../oracle/LandingMatrixRunner.java"),
        ),
        (
            "LandingStepRunner",
            include_str!("../oracle/LandingStepRunner.java"),
        ),
        (
            "LandingVisualRunner",
            include_str!("../oracle/LandingVisualRunner.java"),
        ),
        (
            "LandingTimingSweepRunner",
            include_str!("../oracle/LandingTimingSweepRunner.java"),
        ),
        (
            "LandingManifestationRunner",
            include_str!("../oracle/LandingManifestationRunner.java"),
        ),
        (
            "RampStepRunner",
            include_str!("../oracle/RampStepRunner.java"),
        ),
        (
            "DirtRampStepRunner",
            include_str!("../oracle/DirtRampStepRunner.java"),
        ),
    ];
    for (name, text) in templates {
        fs::write(temp.join(format!("{name}.java")), text)?;
    }
    Ok(())
}
fn car_spec(source: &Path, temp: &Path) -> Result<()> {
    let source = fs::read_to_string(source.join("CarDefine.java"))?;
    let mut java = String::from("import java.io.*;\nclass CarDefine {\n");
    for name in [
        "swits",
        "acelf",
        "handb",
        "airs",
        "airc",
        "turn",
        "grip",
        "bounce",
        "simag",
        "flipy",
        "powerloss",
        "maxmag",
        "dammult",
        "clrad",
        "msquash",
        "moment",
        "comprad",
        "push",
        "revpush",
        "revlift",
        "lift",
    ] {
        let marker = format!("this.{name} = new ");
        let start = source
            .find(&marker)
            .ok_or_else(|| format!("missing car field {name}"))?
            + marker.len();
        let value = source[start..]
            .split(';')
            .next()
            .ok_or("missing car value")?;
        let (ty, _) = value.split_once(" {").ok_or("missing array type")?;
        writeln!(java, "{ty} {name}=new {value};")?;
    }
    java.push_str("int[] enginsignature=new int[56],publish=new int[40],cclass=new int[56];\nString[] names=new String[56],createdby=new String[40];\nfloat[] dishandle=new float[56],outdam=new float[56];\n");
    java.push_str(between(
        &source,
        "    public void loadstat(",
        "    public int servervalue(",
    )?);
    java.push('}');
    fs::write(temp.join("CarDefine.java"), java)?;
    Ok(())
}
fn model_source(source: &Path, temp: &Path) -> Result<()> {
    let cont = fs::read_to_string(source.join("ContO.java"))?;
    let color = between(
        &cont,
        "                        if (string.startsWith(\"c(\"))",
        "                        if (string.startsWith(\"gshadow\"))",
    )?;
    let vertex = between(
        &cont,
        "                        if (string.startsWith(\"p(\"))",
        "                    }\n                    if (string.startsWith(\"</p>\"))",
    )?;
    let scale = between(
        &cont,
        "                if (string.startsWith(\"div(\"))",
        "                if (string.startsWith(\"gwgr(\"))",
    )?;
    let wheel = between(
        &cont,
        "                if (string.startsWith(\"w(\") && n6 < 4)",
        "                    wheels.make(",
    )?;
    let wheels = fs::read_to_string(source.join("Wheels.java"))?;
    let ground = between(
        &wheels,
        "        this.ground = (int)(n3 + 13.0f * n11);",
        "        int n12",
    )?
    .replace("this.ground", "ground");
    let wheel = format!(
        "{wheel}\nint n3wheel=(int)(this.getvalue(\"w\",string,1)*n4*array3[1]);\nint n7=(int)(this.getvalue(\"w\",string,5)*n4);\nfloat n11=n7/10.0f;\n{}\nn6++;}}",
        ground.replace("n3 +", "n3wheel +")
    );
    let getvalue = between(&cont, "    public int getvalue(", "    public int getpy(")?;
    let runner = include_str!("../oracle/ModelRunner.java")
        .replace("@@GETVALUE@@", getvalue)
        .replace("@@COLOR@@", color)
        .replace("@@VERTEX@@", vertex)
        .replace("@@WHEEL@@", &wheel)
        .replace("@@SCALE@@", scale);
    let transform = between(
        &cont,
        "        if (contO.tnt != 0) {",
        "        for (int n2 = 0; n2 < 4; ++n2)",
    )?;
    fs::write(
        temp.join("TransformRunner.java"),
        include_str!("../oracle/TransformRunner.java").replace("@@TRANSFORM@@", transform),
    )?;
    let pile = between(
        &cont,
        "        final Random random = new Random(n);",
        "    public void d(",
    )?;
    fs::write(
        temp.join("PileRunner.java"),
        include_str!("../oracle/PileRunner.java").replace("@@PILE@@", pile),
    )?;
    fs::write(temp.join("ModelRunner.java"), runner)?;
    Ok(())
}
fn medium(source: &Path, temp: &Path) -> Result<()> {
    let source = fs::read_to_string(source.join("Medium.java"))?;
    let method = between(
        &source,
        "    public float random()",
        "    public void watch(",
    )?
    .replace("Math.random()", "source.nextDouble()");
    let java = format!(
        "class Medium {{\nint trk=0;int[] snap=new int[3];int[] cpol={{120,120,120}},cgrnd={{120,120,120}};\nint resdown=0,cntrn=0,trn=0;int[] rand=new int[3];boolean[] diup=new boolean[3];\njava.util.Random source=new java.util.Random(0);\nfloat sin(int n){{return (float)Math.sin(Math.floorMod(n,360)*0.017453292519943295);}}\nfloat cos(int n){{return (float)Math.cos(Math.floorMod(n,360)*0.017453292519943295);}}\n{method}}}"
    );
    fs::write(temp.join("Medium.java"), java)?;
    Ok(())
}
fn command(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!(
            "command {command:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

#[cfg(test)]
mod cli_tests {
    use super::{Action, Arguments};
    use clap::Parser;
    #[test]
    fn writing_requires_explicit_reference() {
        assert!(Arguments::try_parse_from(["tools", "oracle", "--write"]).is_err());
        assert!(
            Arguments::try_parse_from(["tools", "oracle", "reference", "--unexpected"]).is_err()
        );
        let Action::Oracle { reference, write } =
            Arguments::parse_from(["tools", "oracle", "--write", "reference"]).action
        else {
            panic!("expected physics oracle")
        };
        assert!(write);
        assert_eq!(reference.unwrap(), std::path::PathBuf::from("reference"));
    }
}
