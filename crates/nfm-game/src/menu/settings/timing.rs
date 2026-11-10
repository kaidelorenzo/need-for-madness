//! Shared text editor for the physics clock and the AI planning interval.
use nfm_config::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Timing {
    Physics,
    Planning,
}
impl Timing {
    pub fn value(self, values: &Settings) -> String {
        match self {
            Self::Physics => values.tick_hz.to_string(),
            Self::Planning => values
                .ai_planning_interval_ticks
                .map_or_else(|| "auto".into(), |n| n.to_string()),
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Physics => "Default simulation tick rate",
            Self::Planning => "Default AI planning interval",
        }
    }
    pub fn entry_label(self) -> &'static str {
        match self {
            Self::Physics => "Simulation tick rate (20-240 Hz)",
            Self::Planning => "AI planning interval (1-240 physics ticks, or auto)",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Physics => {
                "Enter a whole number from 20 to 240 Hz. Launch files and connected rooms keep their configured rate."
            }
            Self::Planning => {
                "Enter 1-240 physics ticks, or Auto. Auto targets about 20 AI planning updates per second using whole physics ticks. It adjusts with the physics rate, independently of CPU performance. Launch files and connected rooms keep their configured interval."
            }
        }
    }
    pub fn label(self, values: &Settings) -> String {
        match self {
            Self::Physics => format!("Default tick rate: {} Hz", values.tick_hz),
            Self::Planning => values.ai_planning_interval_ticks.map_or_else(
                || "AI planning interval: Auto".into(),
                |n| {
                    let unit = if n == 1 { "tick" } else { "ticks" };
                    format!(
                        "AI planning interval: {n} {unit} ({:.1} Hz)",
                        f64::from(values.tick_hz) / f64::from(n)
                    )
                },
            ),
        }
    }
    pub fn update(self, text: &str, values: &mut Settings) -> Result<(), &'static str> {
        let text = text.trim();
        match self {
            Self::Physics => {
                values.tick_hz = text
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (20..=240).contains(n))
                    .ok_or("Enter a whole-number tick rate from 20 to 240 Hz")?;
            }
            Self::Planning => {
                values.ai_planning_interval_ticks = if text.is_empty()
                    || text.eq_ignore_ascii_case("auto")
                {
                    None
                } else {
                    Some(text.parse::<u16>().ok().filter(|n| (1..=240).contains(n))
                        .ok_or("Enter a whole-number interval from 1 to 240 physics ticks, or auto")?)
                };
            }
        }
        Ok(())
    }
    pub fn apply(self, values: &Settings, race: &mut nfm_content::RaceOptions) {
        match self {
            Self::Physics => race.tick_hz = values.tick_hz,
            Self::Planning => race.ai_planning_interval_ticks = values.ai_planning_interval_ticks,
        }
    }
}
