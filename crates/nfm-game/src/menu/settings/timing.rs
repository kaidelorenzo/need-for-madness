//! Shared text editor for the physics clock and the AI planning interval.
use nfm_config::Settings;
use nfm_sim::definition::automatic_planning_interval;

fn interval(text: &str) -> Result<u16, &'static str> {
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|n| (1..=240).contains(n))
        .ok_or("Enter a whole number from 1 to 240 physics ticks.")
}

fn frequency(tick_hz: u32, ticks: u16) -> String {
    format!("{:.1} Hz", f64::from(tick_hz) / f64::from(ticks))
}

fn period(tick_hz: u32, ticks: u16) -> String {
    let unit = if ticks == 1 { "tick" } else { "ticks" };
    format!("{ticks} {unit} ({})", frequency(tick_hz, ticks))
}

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
                .unwrap_or_else(|| automatic_planning_interval(values.tick_hz))
                .to_string(),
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
            Self::Planning => "Custom interval (1–240 physics ticks)",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Physics => {
                "Enter a whole number from 20 to 240 Hz. Launch files and connected rooms keep their configured rate."
            }
            Self::Planning => {
                "Auto adjusts with the simulation rate to aim for 20 AI updates per second. For a fixed interval, type a number or use + and −. Fewer ticks mean more frequent updates."
            }
        }
    }
    pub fn label(self, values: &Settings) -> String {
        match self {
            Self::Physics => format!("Default tick rate: {} Hz", values.tick_hz),
            Self::Planning => values.ai_planning_interval_ticks.map_or_else(
                || "AI planning interval: Auto".into(),
                |n| format!("AI planning interval: {}", period(values.tick_hz, n)),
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
                values.ai_planning_interval_ticks = Some(interval(text)?);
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

impl super::Panel {
    pub(in crate::menu) fn adjust_planning(&mut self, increase: bool) -> Result<(), &'static str> {
        let ticks = interval(&self.timing)?;
        self.timing = if increase {
            (ticks + 1).min(240)
        } else {
            (ticks - 1).max(1)
        }
        .to_string();
        Ok(())
    }

    pub(in crate::menu) fn planning_labels(&self, values: &Settings) -> (String, String) {
        let hz = values.tick_hz;
        let auto = period(hz, automatic_planning_interval(hz));
        let action = if values.ai_planning_interval_ticks.is_none() {
            "Auto (current)"
        } else {
            "Use Auto"
        };
        let custom = interval(&self.timing).map_or_else(
            |_| "Save custom interval".into(),
            |ticks| format!("Save custom · {}", frequency(hz, ticks)),
        );
        (format!("{action} · {auto}"), custom)
    }
}
