//! Weighted setup-time matching, independent of AI execution and car physics.
use crate::{ai::Role, car_metadata::RoleWeights};

/// Resolve automatic profiles with the same car preferences in every play mode.
/// Explicit profiles bypass this setup step.
/// # Errors
/// Reports unreadable or malformed car metadata.
/// # Panics
/// Requires one desired role per car, as in [`assign`].
pub fn profiles<'a>(
    catalog: &crate::Catalog,
    roles: &[Role],
    ambusher_car: Option<&str>,
    cars: impl IntoIterator<Item = &'a str>,
    seed: u64,
) -> crate::Result<Vec<nfm_sim::ai::config::Profile>> {
    let mut reserve = ambusher_car.filter(|_| roles.contains(&Role::Ambusher));
    let weights = cars
        .into_iter()
        .map(|key| {
            catalog.car_metadata(key).map(|metadata| {
                let weights = metadata.ai.role_weights;
                if reserve == Some(key) && weights.ambusher != 0 {
                    reserve = None;
                    RoleWeights {
                        racer: 0,
                        focused_racer: 0,
                        aggressive: 0,
                        hunter: 0,
                        ambusher: weights.ambusher,
                    }
                } else {
                    weights
                }
            })
        })
        .collect::<crate::Result<Vec<_>>>()?;
    Ok(assign(roles, &weights, seed)
        .into_iter()
        .map(Role::profile)
        .collect())
}

/// Assign desired encounter slots to compatible cars, preferring larger weights.
/// Augmenting paths preserve a feasible role mix instead of letting an early
/// racer assignment consume the only suitable hunter. If the requested mix is
/// impossible, unmatched cars draw from their own allowed roles.
/// # Panics
/// Requires one desired role per car and nonzero validated preference sets.
#[must_use]
pub fn assign(roles: &[Role], cars: &[RoleWeights], seed: u64) -> Vec<Role> {
    assert_eq!(roles.len(), cars.len(), "one role slot per bot");
    assert!(
        cars.iter()
            .all(|w| Role::ALL.iter().any(|&r| w.weight(r) > 0)),
        "validated car preferences"
    );
    let mut rng = fastrand::Rng::with_seed(seed);
    let choices: Vec<_> = roles
        .iter()
        .map(|&role| {
            weighted_order(
                cars.iter().map(|w| u64::from(w.weight(role))).collect(),
                &mut rng,
            )
        })
        .collect();
    let mut slots: Vec<_> = (0..roles.len()).collect();
    rng.shuffle(&mut slots);
    slots.sort_by_key(|&slot| choices[slot].len());
    let mut owners = vec![None; cars.len()];
    for slot in slots {
        place(slot, &choices, &mut owners, &mut vec![false; cars.len()]);
    }
    owners
        .into_iter()
        .zip(cars)
        .map(|(slot, weights)| {
            slot.map_or_else(
                || {
                    let order = weighted_order(
                        Role::ALL
                            .iter()
                            .map(|&r| u64::from(weights.weight(r)))
                            .collect(),
                        &mut rng,
                    );
                    Role::ALL[order[0]]
                },
                |slot| roles[slot],
            )
        })
        .collect()
}
fn place(
    slot: usize,
    choices: &[Vec<usize>],
    owners: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    for &car in &choices[slot] {
        if seen[car] {
            continue;
        }
        seen[car] = true;
        if owners[car].is_none_or(|previous| place(previous, choices, owners, seen)) {
            owners[car] = Some(slot);
            return true;
        }
    }
    false
}
fn weighted_order(mut weights: Vec<u64>, rng: &mut fastrand::Rng) -> Vec<usize> {
    let mut order = Vec::new();
    loop {
        let total: u64 = weights.iter().sum();
        if total == 0 {
            return order;
        }
        let mut draw = rng.u64(0..total);
        for (index, weight) in weights.iter_mut().enumerate() {
            if draw < *weight {
                order.push(index);
                *weight = 0;
                break;
            }
            draw -= *weight;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn racing() -> RoleWeights {
        RoleWeights {
            racer: 1,
            focused_racer: 1,
            aggressive: 0,
            hunter: 0,
            ambusher: 0,
        }
    }
    #[test]
    fn matching_preserves_a_feasible_mix_and_never_assigns_excluded_roles() {
        let cars = [
            RoleWeights {
                hunter: 1,
                ..racing()
            },
            racing(),
        ];
        for seed in 0..100 {
            assert_eq!(
                assign(&[Role::Racer, Role::Hunter], &cars, seed),
                [Role::Hunter, Role::Racer]
            );
            let fallback = assign(&[Role::Hunter, Role::Ambusher], &[racing(); 2], seed);
            assert!(
                fallback
                    .iter()
                    .all(|r| matches!(r, Role::Racer | Role::FocusedRacer))
            );
        }
    }
    #[test]
    fn weights_bias_assignment_and_seed_reproduces_it() {
        let cars = [
            RoleWeights {
                racer: 1,
                hunter: 20,
                ..racing()
            },
            RoleWeights {
                racer: 20,
                hunter: 1,
                ..racing()
            },
        ];
        let roles = [Role::Racer, Role::Hunter];
        let hunters = (0..1000)
            .filter(|&seed| {
                let result = assign(&roles, &cars, seed);
                assert_eq!(result, assign(&roles, &cars, seed));
                result[0] == Role::Hunter
            })
            .count();
        assert!(hunters > 850, "hunter-suited car selected {hunters}/1000");
    }
}
