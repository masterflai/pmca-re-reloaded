//! Several menu settings found in one run.
//!
//! Each setting is switched between two of its values. Instead of one run of
//! three snapshots per setting, every setting gets a code: the snapshots in
//! which it is at its second value. A property that follows one setting
//! changes in exactly the snapshots of that setting's code, so its pattern
//! names the setting.
//!
//! All codes have the same number of bits set. A property that two settings
//! change, or a setting the user forgot to switch, then shows a pattern with
//! more or fewer bits than any code, which is reported instead of being
//! taken for a third setting.

use super::{Candidate, Snapshot};

/// The most settings one run accepts; 20 need eight snapshots.
pub const MAX_SETTINGS: usize = 20;

/// Which setting is at its second value in which snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Snapshots between the first and the last, one per bit of a code.
    pub bits: usize,
    /// One code per setting.
    pub codes: Vec<u32>,
}

impl Plan {
    /// The plan for `settings` settings, or `None` for none or too many.
    #[must_use]
    pub fn new(settings: usize) -> Option<Self> {
        if settings == 0 || settings > MAX_SETTINGS {
            return None;
        }
        let mut bits = 3;
        while choose(bits, weight(bits)) < settings {
            bits += 1;
        }
        let weight = u32::try_from(weight(bits)).ok()?;
        let codes = (1u32..1 << bits).filter(|c| c.count_ones() == weight).take(settings).collect();
        Some(Self { bits, codes })
    }

    /// Snapshots a run takes: the start, one per bit, and the start again.
    #[must_use]
    pub fn snapshots(&self) -> usize {
        self.bits + 2
    }

    /// Whether setting `setting` is at its second value in snapshot `snapshot`,
    /// counted from 0.
    #[must_use]
    pub fn second(&self, setting: usize, snapshot: usize) -> bool {
        (1..=self.bits).contains(&snapshot)
            && self.codes.get(setting).is_some_and(|c| c >> (snapshot - 1) & 1 == 1)
    }

    /// The settings to switch before snapshot `snapshot`, with whether each
    /// goes to its second value.
    #[must_use]
    pub fn changes(&self, snapshot: usize) -> Vec<(usize, bool)> {
        if snapshot == 0 {
            return Vec::new();
        }
        (0..self.codes.len())
            .filter(|&i| self.second(i, snapshot) != self.second(i, snapshot - 1))
            .map(|i| (i, self.second(i, snapshot)))
            .collect()
    }
}

/// Bits set in every code: half, and never fewer than two, so that one missed
/// switch still leaves a change to report.
fn weight(bits: usize) -> usize {
    (bits / 2).max(2)
}

fn choose(n: usize, k: usize) -> usize {
    (0..k).fold(1, |acc, i| acc * (n - i) / (i + 1))
}

/// A property whose pattern is one setting's code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assigned {
    /// Index of the setting.
    pub setting: usize,
    /// The property; `consistent` when it held one value at the first and
    /// one at the second menu value throughout.
    pub candidate: Candidate,
}

/// A property that followed the menu, but in no setting's pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmatched {
    /// The property.
    pub candidate: Candidate,
    /// The snapshots it differed from the first in, as a code.
    pub pattern: u32,
    /// Settings one snapshot away from this pattern, with that snapshot
    /// (counted from 0): likely switched wrongly there. Only for a pattern
    /// with fewer changes than a code.
    pub near: Vec<(usize, usize)>,
    /// Settings whose codes together make up this pattern: the property
    /// follows more than one of them. Only for a pattern with more changes
    /// than a code.
    pub shared: Vec<usize>,
}

/// What a group run showed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Evaluation {
    /// Properties that belong to one setting, by setting.
    pub assigned: Vec<Assigned>,
    /// Properties that followed the menu in a pattern no code has.
    pub unmatched: Vec<Unmatched>,
    /// Properties that changed and did not return: the camera's running state.
    pub running: Vec<Candidate>,
    /// Properties present in every snapshot.
    pub compared: usize,
}

/// Compare the snapshots of a group run, taken as `plan` says.
///
/// Empty unless there is exactly one snapshot per step of the plan.
#[must_use]
pub fn evaluate(plan: &Plan, snapshots: &[Snapshot]) -> Evaluation {
    let mut out = Evaluation::default();
    if snapshots.len() != plan.snapshots() {
        return out;
    }
    let (first, last) = (&snapshots[0], &snapshots[snapshots.len() - 1]);
    for (&id, start) in &first.entries {
        let Some(values) =
            snapshots.iter().map(|s| s.get(id).map(|e| e.data.clone())).collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        out.compared += 1;
        if values.iter().all(|v| *v == start.data) {
            continue;
        }
        let candidate = |consistent| Candidate {
            id,
            attr: start.attr,
            reset: start.reset.clone(),
            values: values.clone(),
            consistent,
        };
        if last.get(id).map(|e| &e.data) != Some(&start.data) {
            out.running.push(candidate(false));
            continue;
        }
        let pattern = (1..=plan.bits)
            .filter(|&s| values[s] != start.data)
            .fold(0u32, |p, s| p | 1 << (s - 1));
        let mut seconds = (1..=plan.bits).filter(|&s| values[s] != start.data).map(|s| &values[s]);
        let one_second = seconds.next().is_some_and(|v| seconds.all(|w| w == v));
        match plan.codes.iter().position(|&c| c == pattern) {
            Some(setting) => {
                out.assigned.push(Assigned { setting, candidate: candidate(one_second) });
            }
            None => {
                let weight = plan.codes.first().map_or(0, |c| c.count_ones());
                let near = if pattern.count_ones() < weight {
                    plan.codes
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| (*c ^ pattern).count_ones() == 1)
                        .map(|(i, c)| (i, (c ^ pattern).trailing_zeros() as usize + 1))
                        .collect()
                } else {
                    Vec::new()
                };
                let inside: Vec<usize> =
                    (0..plan.codes.len()).filter(|&i| plan.codes[i] & !pattern == 0).collect();
                let union = inside.iter().fold(0, |u, &i| u | plan.codes[i]);
                let shared = if pattern.count_ones() > weight && union == pattern {
                    inside
                } else {
                    Vec::new()
                };
                out.unmatched.push(Unmatched {
                    candidate: candidate(false),
                    pattern,
                    near,
                    shared,
                });
            }
        }
    }
    out.assigned.sort_by_key(|a| (a.setting, !a.candidate.consistent, a.candidate.id));
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::snap;
    use super::*;

    #[test]
    fn plans_need_few_snapshots_and_codes_of_one_weight() {
        for (settings, snapshots) in [(1, 5), (3, 5), (6, 6), (10, 7), (20, 8)] {
            let plan = Plan::new(settings).unwrap();
            assert_eq!((plan.codes.len(), plan.snapshots()), (settings, snapshots), "{settings}");
            let weight = plan.codes[0].count_ones();
            assert!(plan.codes.iter().all(|c| c.count_ones() == weight));
            let mut sorted = plan.codes.clone();
            sorted.dedup();
            assert_eq!(sorted.len(), settings);
        }
        assert!(Plan::new(0).is_none());
        assert!(Plan::new(MAX_SETTINGS + 1).is_none());
    }

    #[test]
    fn every_setting_starts_and_ends_at_its_first_value() {
        let plan = Plan::new(6).unwrap();
        let last = plan.snapshots() - 1;
        for i in 0..6 {
            assert!(!plan.second(i, 0) && !plan.second(i, last));
        }
        // Switching back before the last snapshot undoes exactly what is set.
        let back: Vec<usize> = plan.changes(last).iter().map(|&(i, _)| i).collect();
        let set: Vec<usize> = (0..6).filter(|&i| plan.second(i, last - 1)).collect();
        assert_eq!(back, set);
        assert!(plan.changes(last).iter().all(|&(_, second)| !second));
    }

    const A: u32 = 0x0164_0001;
    const B: u32 = 0x0107_09ed;
    const C: u32 = 0x0107_0013;
    const COUNTER: u32 = 0x003c_04b6;

    /// The snapshots of a run in which each of `ids` follows its setting, as
    /// far as `switched` says it was switched.
    fn run(plan: &Plan, ids: &[u32], switched: impl Fn(usize, usize) -> bool) -> Vec<Snapshot> {
        (0..plan.snapshots())
            .map(|s| {
                let counter = [u8::try_from(s).unwrap(), 0];
                let mut changes: Vec<(u32, &[u8])> = ids
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| switched(i, s))
                    .map(|(_, &id)| (id, &[1u8][..]))
                    .collect();
                changes.push((COUNTER, &counter[..]));
                snap(&format!("{s}"), &changes)
            })
            .collect()
    }

    #[test]
    fn each_property_is_named_by_the_setting_whose_code_it_shows() {
        let plan = Plan::new(3).unwrap();
        let eval = evaluate(&plan, &run(&plan, &[A, B, C], |i, s| plan.second(i, s)));
        let found: Vec<(usize, u32, bool)> = eval
            .assigned
            .iter()
            .map(|a| (a.setting, a.candidate.id, a.candidate.consistent))
            .collect();
        assert_eq!(found, vec![(0, A, true), (1, B, true), (2, C, true)]);
        assert!(eval.unmatched.is_empty());
        assert_eq!(eval.running.iter().map(|c| c.id).collect::<Vec<_>>(), vec![COUNTER]);
    }

    #[test]
    fn a_forgotten_switch_is_reported_with_the_setting_and_snapshot() {
        let plan = Plan::new(3).unwrap();
        let missed = (1..=plan.bits).find(|&s| plan.second(1, s)).unwrap();
        let eval = evaluate(
            &plan,
            &run(&plan, &[A, B, C], |i, s| plan.second(i, s) && (i, s) != (1, missed)),
        );
        assert!(eval.assigned.iter().all(|a| a.candidate.id != B));
        let u = eval.unmatched.iter().find(|u| u.candidate.id == B).unwrap();
        assert!(u.near.contains(&(1, missed)));
    }

    #[test]
    fn a_property_two_settings_change_is_not_taken_for_a_third() {
        let plan = Plan::new(6).unwrap();
        // One property set whenever setting 0 or setting 1 is switched.
        let eval =
            evaluate(&plan, &run(&plan, &[A], |_, s| plan.second(0, s) || plan.second(1, s)));
        assert!(eval.assigned.is_empty());
        assert_eq!(eval.unmatched.len(), 1);
        let u = &eval.unmatched[0];
        assert!(u.near.is_empty(), "not a forgotten switch");
        assert!(u.shared.contains(&0) && u.shared.contains(&1));
    }

    #[test]
    fn the_shape_measured_on_an_ilce_6000_names_the_settings_it_follows() {
        // Test 5.58: six settings, two places changed with three of them.
        let plan = Plan::new(6).unwrap();
        assert_eq!(plan.codes, [3, 5, 6, 9, 10, 12]);
        let eval = evaluate(
            &plan,
            &run(&plan, &[A], |_, s| plan.second(0, s) || plan.second(3, s) || plan.second(4, s)),
        );
        assert_eq!(eval.unmatched[0].shared, [0, 3, 4]);
    }

    #[test]
    fn a_run_with_a_missing_snapshot_shows_nothing() {
        let plan = Plan::new(3).unwrap();
        let mut snaps = run(&plan, &[A, B, C], |i, s| plan.second(i, s));
        snaps.pop();
        assert_eq!(evaluate(&plan, &snaps), Evaluation::default());
    }
}
