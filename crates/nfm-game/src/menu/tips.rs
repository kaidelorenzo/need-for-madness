//! Stage-selection advice adapted from Java's loading-screen hints.
//! Omit scripted boss encounters and disabled guidance: our lineup is random
//! and the route arrow remains available on every stage.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L2828>
pub(super) fn stage_tip(index: usize) -> &'static str {
    match index + 1 {
        1 | 11 => "Pass through every checkpoint in order to complete a lap.",
        2 | 12 | 17 => {
            "More power makes your car faster and stronger. Land stunts to keep it high!"
        }
        3 | 14 => {
            "Try wasting your opponents instead of racing. Toggle guidance to find nearby cars."
        }
        4 => "Better stunts earn more power. Combine loops, rolls and spins, then land upright.",
        5 => "Power helps in a fight too. Refill it before taking on heavier cars.",
        18 => "Your approach to a ramp changes your flight. Line up the landing before taking off.",
        20 => {
            "Forward loops push your car forward in the air. Keep your power high and use the ramps."
        }
        22 | 23 => {
            "Heavy cars can win by wasting opponents. Keep enough power to make the hits count."
        }
        26 => {
            "Study the split routes and changing levels. Keep your power high and watch the guidance arrow."
        }
        _ => {
            "Win by finishing first or wasting every opponent. Land stunts to replenish your power."
        }
    }
}
