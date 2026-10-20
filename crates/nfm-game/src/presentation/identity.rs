//! Shared rules for distinguishing human players and duplicate bot models.
use nfm_sim::definition::{Driver, RaceDefinition};

// Human identities remain useful online. Bots only need a label when another
// bot uses the same car artwork; paint overrides do not change model identity.
pub(super) fn needs_nameplate(race: &RaceDefinition, slot: usize) -> bool {
    if race.drivers()[slot] == Driver::Human {
        return true;
    }
    let model = race.cars()[slot].model();
    race.cars()
        .iter()
        .zip(race.drivers())
        .enumerate()
        .any(|(other, (car, driver))| {
            other != slot
                && *driver == Driver::Ai
                && car.model().polygons() == model.polygons()
                && car.model().wheels() == model.wheels()
        })
}

pub(super) fn target_label<'a>(
    race: &'a RaceDefinition,
    slot: usize,
    model_key: Option<&'a str>,
) -> &'a str {
    if !needs_nameplate(race, slot)
        && let Some(key) = model_key
    {
        crate::content::car_label(key)
    } else {
        race.label(nfm_sim::race::PlayerId(
            u8::try_from(slot).expect("validated roster"),
        ))
    }
}

/// Use the agreed roster's car key for unique bots, preserving human nicknames.
pub(super) fn roster_label<'a>(
    race: &'a RaceDefinition,
    slot: usize,
    cars: &'a [String],
) -> &'a str {
    target_label(
        race,
        slot,
        cars.get(if cars.len() == 1 { 0 } else { slot })
            .map(String::as_str),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::race::Track;
    #[test]
    fn bot_labels_only_disambiguate_duplicate_bot_models() {
        let catalog = nfm_content::Catalog::embedded();
        let tornado = catalog.car("2000tornados").unwrap();
        let formula = catalog.car("formula7").unwrap();
        let unique = RaceDefinition::new(
            Track::default(),
            vec![tornado.clone(), tornado.clone(), formula.clone()],
            0,
        )
        .unwrap()
        .with_bots(2)
        .unwrap();
        assert!(needs_nameplate(&unique, 0));
        assert!(
            !needs_nameplate(&unique, 1),
            "matching the human car alone needs no bot label"
        );
        assert!(!needs_nameplate(&unique, 2));
        assert_eq!(target_label(&unique, 0, Some("2000tornados")), "Player 1");
        assert_eq!(
            target_label(&unique, 1, Some("2000tornados")),
            "Tornado Shark"
        );
        assert_eq!(target_label(&unique, 2, Some("formula7")), "Formula 7");
        assert_eq!(target_label(&unique, 2, None), "Bot 2");
        assert_eq!(target_label(&unique, 2, Some("cars/custom.rad")), "custom");
        let duplicates = RaceDefinition::new(
            Track::default(),
            vec![formula, tornado, catalog.car("2000tornados").unwrap()],
            0,
        )
        .unwrap()
        .with_bots(2)
        .unwrap()
        .with_paint(&[nfm_sim::definition::CarPaint {
            primary: Some([255, 0, 0]),
            secondary: None,
        }])
        .unwrap();
        assert!(needs_nameplate(&duplicates, 0));
        assert!(needs_nameplate(&duplicates, 1));
        assert!(needs_nameplate(&duplicates, 2));
        assert_eq!(target_label(&duplicates, 1, Some("2000tornados")), "Bot 1");
        assert_eq!(target_label(&duplicates, 2, Some("2000tornados")), "Bot 2");
    }
}
