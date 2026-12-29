//! The pattern targets of several plans of one configuration, in one order.
//!
//! A value a run gives a parameter, or a recipe the make it starts, may decide which
//! pattern rules there are. Which of the ones a name fits makes it follows from the order
//! they stand in, so a plan that states them for every such value states them in an order
//! that has the ones of each value in theirs. One that a value has no rule for stands there
//! as a target with none.

use super::with_no_rule;
use crate::plan::{ArtefactPlan, Plan};

/// One list that has the names of each of `lists` in their order, and where in it those of
/// each stand.
pub(super) fn in_one_order(lists: &[Vec<String>]) -> (Vec<String>, Vec<Vec<usize>>) {
    let mut order: Vec<String> = Vec::new();
    let mut places: Vec<Vec<usize>> = Vec::new();
    for list in lists {
        // How many of the names from the `i`th of the order and the `j`th of the list on
        // stand in both.
        let mut shared = vec![vec![0; list.len() + 1]; order.len() + 1];
        for i in (0..order.len()).rev() {
            for j in (0..list.len()).rev() {
                shared[i][j] = match order[i] == list[j] {
                    true => shared[i + 1][j + 1] + 1,
                    false => shared[i + 1][j].max(shared[i][j + 1]),
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        let mut joined: Vec<String> = Vec::new();
        let (mut of_the_order, mut of_the_list) = (Vec::new(), Vec::new());
        while i < order.len() || j < list.len() {
            let both = i < order.len() && j < list.len() && order[i] == list[j];
            let from_the_order = both || (i < order.len() && (j == list.len() || shared[i + 1][j] >= shared[i][j + 1]));
            let at = joined.len();
            joined.push(if from_the_order { order[i].clone() } else { list[j].clone() });
            if from_the_order {
                of_the_order.push(at);
                i += 1;
            }
            if both || !from_the_order {
                of_the_list.push(at);
                j += 1;
            }
        }
        places.iter_mut().flatten().for_each(|place| *place = of_the_order[*place]);
        places.push(of_the_list);
        order = joined;
    }
    (order, places)
}

/// The names of the pattern targets of `plan`, in the order it states them: each for every
/// name of its shape.
pub(super) fn patterns_of(plan: &Plan) -> Vec<String> {
    plan.pattern_targets.iter().filter(|a| a.only_for.is_none()).map(|a| a.target.clone()).collect()
}

/// Where `by`, how many pattern targets come before one thing a plan says of a name, is in an
/// order the pattern targets of the plan have these `places` in.
pub(super) fn placed(by: usize, places: &[usize]) -> usize {
    places.get(by).copied().unwrap_or_else(|| places.last().map_or(by, |last| last + 1 + by - places.len()))
}

/// Have `plan` state its pattern targets in `order`, where its own have these `places`: with
/// one that has no rule for each other name in it.
pub(super) fn stand_in(plan: &mut Plan, order: &[String], places: &[usize]) {
    let mut own = std::mem::take(&mut plan.pattern_targets).into_iter().peekable();
    // Those for one name stand ahead of the one for every name they go with.
    let mut next = |out: &mut Vec<ArtefactPlan>| {
        for a in own.by_ref() {
            let of_every_name = a.only_for.is_none();
            out.push(a);
            if of_every_name {
                break;
            }
        }
    };
    let mut out = Vec::new();
    for (at, name) in order.iter().enumerate() {
        match places.contains(&at) {
            true => next(&mut out),
            false => out.push(with_no_rule(name)),
        }
    }
    next(&mut out);
    plan.pattern_targets = out;
}

/// Leave out of `plan` the pattern targets that have a rule in no run.
pub(super) fn drop_those_of_no_run(plan: &mut Plan) {
    plan.pattern_targets.retain(|a| !(a.missing_rule && a.branches.is_empty()));
}

#[cfg(test)]
mod tests {
    use super::in_one_order;

    #[test]
    fn each_list_has_its_order_in_the_one() {
        let list = |text: &str| text.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        for lists in [vec!["a b c", "b c d", "a d"], vec!["a b", "b a"], vec!["", "a"], vec!["a a b", "a b b"], vec!["x", "y", "x y", "y x"]] {
            let lists: Vec<Vec<String>> = lists.into_iter().map(list).collect();
            let (order, places) = in_one_order(&lists);
            for (list, places) in lists.iter().zip(&places) {
                assert_eq!(places.iter().map(|at| order[*at].clone()).collect::<Vec<_>>(), *list, "in {order:?}");
                assert!(places.windows(2).all(|two| two[0] < two[1]), "{places:?} in {order:?}");
            }
            assert!((0..order.len()).all(|at| places.iter().any(|of| of.contains(&at))), "{order:?} has a name of none");
        }
    }
}
