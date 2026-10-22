//! Finalize random menu opponents once, before content agreement and simulation.
use nfm_content::RaceOptions;
use nfm_sim::ai::config::Profile;

pub(super) fn finalize(options: &mut RaceOptions) -> nfm_content::Result<()> {
    let count = usize::from(options.bots);
    if count == 0 {
        options.ai.clear();
    } else if options.ai.is_empty() {
        let catalog = options.directory.as_ref().map_or_else(
            nfm_content::Catalog::embedded,
            nfm_content::Catalog::directory,
        );
        let encounter = catalog.stage_metadata(&options.stage)?.ai;
        if !encounter.roles.is_empty() {
            options.ai = encounter.profiles(count);
            fastrand::shuffle(&mut options.ai);
            return Ok(());
        }
        // Every multi-bot race has both roles, with a random count and order.
        let wasters = if count == 1 {
            usize::from(fastrand::bool())
        } else {
            fastrand::usize(1..count)
        };
        options.ai = (0..count)
            .map(|i| {
                if i < wasters {
                    Profile::advanced_aggressor()
                } else {
                    Profile::advanced_racer()
                }
            })
            .collect();
        fastrand::shuffle(&mut options.ai);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixtures_have_both_strong_roles_and_stay_fixed_after_finalization() {
        for _ in 0..12 {
            let mut options = RaceOptions {
                bots: 6,
                ..Default::default()
            };
            finalize(&mut options).unwrap();
            assert_eq!(options.ai.len(), 6);
            assert!(options.ai.contains(&Profile::advanced_racer()));
            assert!(options.ai.contains(&Profile::advanced_aggressor()));
            assert!(options.ai.contains(&Profile::focused_racer()));
            assert!(
                options
                    .ai
                    .iter()
                    .all(|profile| profile == &Profile::advanced_racer()
                        || profile == &Profile::advanced_aggressor()
                        || profile == &Profile::focused_racer())
            );
            let agreed = options.ai.clone();
            finalize(&mut options).unwrap();
            assert_eq!(options.ai, agreed);
        }
    }
    #[test]
    fn explicit_profiles_are_kept_and_zero_or_one_bot_is_valid() {
        let mut options = RaceOptions {
            bots: 6,
            ai: vec![Profile::default()],
            ..Default::default()
        };
        finalize(&mut options).unwrap();
        assert_eq!(options.ai, vec![Profile::default()]);
        options.bots = 0;
        finalize(&mut options).unwrap();
        assert_eq!(options.ai, []);
        options.bots = 1;
        finalize(&mut options).unwrap();
        assert_eq!(options.ai.len(), 1);
        assert!(options.ai[0].validate().is_ok());
    }
}
