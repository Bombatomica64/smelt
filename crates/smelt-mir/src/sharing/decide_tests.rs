//! The cheapest answer against every answer, on small programs.

#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "every number is small, and a body has at least one block"
)]

use super::check::{EXACT_FIELDS, settled};
use super::decide::{Decision, Search, decide};
use super::measure::copies_by_depth;
use super::runs::Prices;
use super::search::{Cost, Method, Problem, Reach, cheapest};
use super::table::witness_of;
use super::translate::{Model, Spot};
use super::{Answer, Block, Body, Path, Step};
use crate::{BlockId, BodyOwner, FuncId};

/// The first number of a place that makes a value.
const FIRST_PLACE: usize = 1000;

/// A model of `program` in which every choice is open, where each function has
/// as many names as `names` says.
pub(super) fn open_model(program: Vec<Body>, names: &[usize], sites: usize) -> Model {
    let mut made = 0;
    let mut kind = Vec::new();
    for count in names {
        kind.push((made..made + count).collect());
        made += count;
    }
    let spot = Spot {
        owner: BodyOwner::Function(FuncId(0)),
        block: BlockId(0),
        statement: None,
        operand: 0,
        local: None,
        ty: None,
        copies: false,
        asks: false,
    };
    Model {
        program,
        kind,
        settled: vec![None; made],
        parameters: made,
        sites: vec![spot; sites],
        ..Model::default()
    }
}

/// The least cost of an answer without a clash, by trying every one.
fn least(model: &Model, weight: &[Cost]) -> Option<Cost> {
    let kinds = model.settled.len();
    let sites = model.sites.len();
    let bit = |bits: usize, index: usize| bits >> index & 1 == 1;
    let mut found = None;
    for copying in 0..1_usize << sites {
        let paid = weight
            .iter()
            .zip(0..)
            .filter(|(_, site)| bit(copying, *site));
        let cost = paid.map(|(price, _)| *price).sum();
        if found.is_some_and(|known| known <= cost) {
            continue;
        }
        let is_right = (0..1_usize << kinds).any(|owning| {
            let owns = |names: &Vec<usize>| names.iter().map(|kind| bit(owning, *kind)).collect();
            let answer = Answer {
                owns: model.kind.iter().map(owns).collect(),
                copies: (0..sites).map(|site| bit(copying, site)).collect(),
            };
            settled(&model.program, &answer, model.uses())
        });
        if is_right {
            found = Some(cost);
        }
    }
    found
}

/// Compares both methods with every answer. The least cost.
pub(super) fn compare(model: &Model, weight: &[Cost]) -> Result<Option<Cost>, String> {
    let expected = least(model, weight);
    for method in [Method::BranchAndBound, Method::AStar] {
        let search = Search {
            method,
            most: 100_000,
            certify: true,
            exact: EXACT_FIELDS,
            weight,
        };
        let decided = decide(model, search);
        let cost = decided.as_ref().map(|it| {
            let copies = it.answer.copies.iter().zip(weight);
            copies
                .filter(|(is_copy, _)| **is_copy)
                .map(|(_, price)| *price)
                .sum::<Cost>()
        });
        if cost != expected {
            return Err(format!(
                "{method:?} finds {cost:?}, the least is {expected:?}"
            ));
        }
        let Some(decision) = decided else { continue };
        obstacles(model, &decision)?;
        for group in decision.groups {
            if group.found.bound > group.found.cost {
                return Err(format!("{method:?} has a bound above the cost: {group:?}"));
            }
        }
    }
    Ok(expected)
}

/// Asks that an answer found by looking at few partial ones is right and costs no
/// less than `least`. How many of its groups were cut short.
fn cut_short(model: &Model, weight: &[Cost], least: Cost) -> Result<usize, String> {
    let mut cut = 0;
    for most in [0, 1, 3] {
        let search = Search {
            method: Method::BranchAndBound,
            most,
            weight,
            certify: false,
            exact: EXACT_FIELDS,
        };
        let decision = decide(model, search).ok_or_else(|| format!("no answer with {most}"))?;
        let copies = decision.answer.copies.iter().zip(weight);
        let cost: Cost = copies
            .filter_map(|(is_copy, price)| is_copy.then_some(*price))
            .sum();
        let short = decision.groups.iter().filter(|it| it.found.is_cut).count();
        if cost < least || (short == 0 && cost != least) {
            return Err(format!(
                "{cost} with {most} and {short} groups cut, the least is {least}"
            ));
        }
        cut += short;
    }
    Ok(cut)
}

/// Asks that every copy of a cheapest answer has something in its way.
fn obstacles(model: &Model, decision: &Decision) -> Result<(), String> {
    for (site, is_copy) in decision.answer.copies.iter().enumerate() {
        if *is_copy && witness_of(model, decision, site).is_none() {
            return Err(format!("the copy at site {site} has nothing in its way"));
        }
    }
    Ok(())
}

/// Numbers that look random and are the same on every run.
struct Numbers(u64);

impl Numbers {
    /// A price from 1 to 3.
    fn price(&mut self) -> Cost {
        [1, 2, 3][self.below(3)]
    }

    /// Fewer than `end` fields, each one of two.
    fn path(&mut self, end: usize) -> Path {
        (0..self.below(end)).map(|_| self.below(2)).collect()
    }

    /// The next number below `end`.
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % end
    }
}

/// A function with `names` names, the first `parameters` of them its parameters.
/// `callee` has two parameters if it is there.
fn body(
    numbers: &mut Numbers,
    names: usize,
    parameters: usize,
    sites: &mut usize,
    callee: Option<usize>,
) -> Body {
    let count = 1 + numbers.below(3);
    let mut blocks = vec![Block::default(); count];
    // Every name has a value before a step uses it.
    let first = (parameters..names).map(|name| Step::Fresh {
        place: FIRST_PLACE + name,
        name,
    });
    blocks[0].steps = first.collect();
    for (index, block) in blocks.iter_mut().enumerate() {
        for _ in 0..=numbers.below(3) {
            let name = numbers.below(names);
            let other = numbers.below(names);
            block.steps.push(match numbers.below(8) {
                0 => Step::Fresh {
                    place: FIRST_PLACE + 100 * (index + 1) + block.steps.len(),
                    name,
                },
                1 => Step::Change(name, numbers.path(3)),
                2 => Step::Look(name, numbers.path(3)),
                3 if callee.is_some() => Step::Call {
                    function: callee.unwrap_or(0),
                    args: vec![name, other],
                },
                4 if *sites < 5 => {
                    *sites += 1;
                    Step::Part {
                        site: *sites - 1,
                        to: name,
                        from: other,
                        path: numbers.path(3),
                    }
                }
                5 if *sites > 0 => Step::Ends([numbers.below(*sites)].into()),
                6 if numbers.below(2) == 0 => Step::Store(name, numbers.path(3)),
                // No value holds one of its own type: as many fields lead from
                // one name to another as there are between their types.
                _ if *sites < 5 && name != other && name % 3 >= other % 3 => {
                    *sites += 1;
                    Step::Site {
                        site: *sites - 1,
                        to: name,
                        from: other,
                        path: (other % 3..name % 3).map(|_| numbers.below(2)).collect(),
                    }
                }
                _ => Step::Look(name, numbers.path(3)),
            });
        }
        block
            .steps
            .push(Step::Look(numbers.below(names), Path::new()));
        for _ in 0..numbers.below(3) {
            block.next.push(numbers.below(count));
        }
    }
    Body { blocks }
}

/// Compares 200 programs that `seed` gives.
fn compare_programs(seed: u64) -> Result<(), String> {
    let mut numbers = Numbers(seed);
    let mut costly = 0;
    let mut cut = 0;
    for run in 0..200_u32 {
        let mut sites = 0;
        let program = vec![
            body(&mut numbers, 4, 1, &mut sites, Some(1)),
            body(&mut numbers, 3, 2, &mut sites, None),
        ];
        let weight: Vec<Cost> = (0..sites).map(|_| numbers.price()).collect();
        let model = open_model(program, &[4, 3], sites);
        let least = compare(&model, &weight).map_err(|problem| {
            format!("program {run}: {problem}\n{:#?}\n{weight:?}", model.program)
        })?;
        costly += usize::from(least.is_some_and(|cost| cost > 0));
        if let Some(cost) = least {
            cut += cut_short(&model, &weight, cost)?;
        }
    }
    if costly > 20 && cut > 20 {
        Ok(())
    } else {
        Err(format!(
            "only {costly} programs need a copy, {cut} groups were cut"
        ))
    }
}

/// What a copy at each of three sites costs, by sites first.
fn prices(runs: [u64; 3], today: [bool; 3]) -> Vec<Cost> {
    let prices = Prices {
        runs: &runs,
        size: &[1; 3],
        rank: &today.map(|copies: bool| u8::from(!copies)),
    };
    prices.sites_first()
}

#[test]
fn a_site_costs_more_than_all_runs() -> Result<(), String> {
    let cost = prices([1_000_000_000, 5, 5], [true, false, false]);
    if cost[0] < cost[1] + cost[2] {
        Ok(())
    } else {
        Err(format!("one site costs as much as two: {cost:?}"))
    }
}

#[test]
fn a_run_costs_more_than_every_new_place() -> Result<(), String> {
    let cost = prices([4, 3, 2], [true, false, false]);
    // Two sites each: six runs with one new place, five with two.
    if cost[0] + cost[2] > cost[1] + cost[2] {
        Ok(())
    } else {
        Err(format!("a new place costs as much as a run: {cost:?}"))
    }
}

#[test]
fn a_smaller_copy_comes_before_the_place_of_today() -> Result<(), String> {
    let prices = Prices {
        runs: &[4, 4, 3],
        size: &[5, 1, 64],
        rank: &[0, 1, 1],
    };
    let cost = prices.sites_first();
    if cost[1] < cost[0] && cost[2] < cost[1] {
        Ok(())
    } else {
        Err(format!("runs come first, then size: {cost:?}"))
    }
}

/// A value goes from 0 to 1 to 2, and 0 and 2 are both changed after. One of the two
/// sites has to copy, and either will do. The first site has the number `first`.
fn either_copies(first: usize) -> Body {
    let steps = vec![
        Step::Fresh {
            place: FIRST_PLACE + first,
            name: 0,
        },
        Step::Site {
            site: first,
            to: 1,
            from: 0,
            path: Path::new(),
        },
        Step::Site {
            site: first + 1,
            to: 2,
            from: 1,
            path: Path::new(),
        },
        Step::Change(2, Path::new()),
        Step::Change(0, Path::new()),
        Step::Look(2, Path::new()),
        Step::Look(0, Path::new()),
    ];
    let next = Vec::new();
    Body {
        blocks: vec![Block { steps, next }],
    }
}

/// A value goes from 0 to 1 at `site`, and both are changed after: it has to copy.
fn has_to_copy(site: usize) -> Body {
    let steps = vec![
        Step::Fresh {
            place: FIRST_PLACE + site,
            name: 0,
        },
        Step::Site {
            site,
            to: 1,
            from: 0,
            path: Path::new(),
        },
        Step::Change(1, Path::new()),
        Step::Change(0, Path::new()),
        Step::Look(1, Path::new()),
        Step::Look(0, Path::new()),
    ];
    let next = Vec::new();
    Body {
        blocks: vec![Block { steps, next }],
    }
}

/// A group that takes too long keeps an answer that is right, and the others keep
/// the cheapest.
#[test]
fn a_group_that_takes_too_long_is_cut_alone() -> Result<(), String> {
    let program = vec![either_copies(0), has_to_copy(2)];
    let model = open_model(program, &[3, 2], 3);
    let mut answers = Vec::new();
    for most in [3, 1000] {
        let search = Search {
            method: Method::BranchAndBound,
            most,
            weight: &[1, 1, 1],
            certify: false,
            exact: EXACT_FIELDS,
        };
        let decision = decide(&model, search).ok_or("no answer")?;
        let cut = decision.groups.iter().map(|group| group.found.is_cut);
        let short = cut.filter(|is_cut| *is_cut).count();
        let copied = decision.answer.copies.iter().filter(|copies| **copies);
        answers.push((short, copied.count(), decision.answer.copies[2]));
    }
    if answers == [(1, 2, true), (0, 2, true)] {
        Ok(())
    } else {
        Err(format!("groups cut, copies: {answers:?}"))
    }
}

#[test]
fn a_copy_stays_where_it_is_today_between_equals() -> Result<(), String> {
    let model = open_model(vec![either_copies(0)], &[3], 2);
    for today in [[true, false], [false, true]] {
        let prices = Prices {
            runs: &[1, 1],
            size: &[1, 1],
            rank: &today.map(|copies: bool| u8::from(!copies)),
        };
        for weight in [prices.sites_first(), prices.runs_first()] {
            compare(&model, &weight)?;
            let search = Search {
                method: Method::BranchAndBound,
                most: 1000,
                certify: false,
                exact: EXACT_FIELDS,
                weight: &weight,
            };
            let found = decide(&model, search).ok_or("no answer")?;
            if found.answer.copies != today {
                return Err(format!("{:?} instead of {today:?}", found.answer.copies));
            }
        }
    }
    Ok(())
}

/// Further in than the notes are exact, a field stands for the ones beside it too.
/// The count of what that costs says so.
#[test]
fn a_copy_that_only_the_depth_of_the_notes_asks_for_is_counted() {
    let copies = |around: usize| {
        let field = |last: usize| -> Path { [vec![0; around], vec![last]].concat() };
        let taken = |site, last| Step::Site {
            site,
            to: site + 1,
            from: 0,
            path: field(last),
        };
        let steps = vec![
            Step::Fresh {
                place: FIRST_PLACE,
                name: 0,
            },
            taken(0, 0),
            taken(1, 1),
            Step::Look(1, Path::new()),
            Step::Look(0, field(0)),
        ];
        let next = Vec::new();
        let body = Body {
            blocks: vec![Block { steps, next }],
        };
        let mut model = open_model(vec![body], &[3], 2);
        model.settled[2] = Some(true);
        copies_by_depth(&model, &[1, 1])
    };
    assert_eq!([copies(EXACT_FIELDS - 1), copies(EXACT_FIELDS)], [0, 1]);
}

/// One test for each seed, so that they run side by side.
macro_rules! programs {
    ($($name:ident: $seed:literal;)*) => {
        $(
            #[test]
            fn $name() -> Result<(), String> {
                compare_programs($seed)
            }
        )*
    };
}

programs! {
    the_cheapest_answer_is_the_least_of_all_1: 7;
    the_cheapest_answer_is_the_least_of_all_2: 11;
    the_cheapest_answer_is_the_least_of_all_3: 13;
    the_cheapest_answer_is_the_least_of_all_4: 17;
}

/// Problems with many conflicts, against every answer there is. How many partial
/// answers are looked at, and what the bounds come to, was the same when each bound
/// was worked out from nothing: a search that is cut depends on both.
#[test]
fn the_bound_of_a_conflict_is_never_more_than_an_answer() -> Result<(), String> {
    const CHOICES: usize = 9;
    let mut random = Numbers(7);
    let mut looked = 0;
    let mut bounds = 0;
    for number in 0..3000_usize {
        let mut clauses = Vec::new();
        for _ in 0..8_usize + random.below(12) {
            let literal = |from: &mut Numbers| (from.below(CHOICES), from.below(3) > 0);
            clauses.push(
                (0..2 + random.below(2))
                    .map(|_| literal(&mut random))
                    .collect(),
            );
        }
        // The last ones cost nothing, and conflicts need those.
        let cost: Vec<Cost> = [3, 1, 2, 5, 1, 0, 0, 0, 0].to_vec();
        let usual = vec![false; CHOICES];
        let problem = Problem {
            cost,
            usual,
            clauses,
        };
        let least = (0..1_usize << CHOICES)
            .filter(|answer| {
                let holds = |(choice, value): &(usize, bool)| (answer >> choice & 1 == 1) == *value;
                problem
                    .clauses
                    .iter()
                    .all(|clause| clause.iter().any(holds))
            })
            .map(|answer| {
                let paid = (0..CHOICES).filter(|choice| answer >> choice & 1 == 1);
                paid.map(|choice| problem.cost[choice]).sum::<Cost>()
            })
            .min();
        let reach = Reach {
            most: 1000,
            certify: false,
        };
        let found = cheapest(&problem, Method::BranchAndBound, reach);
        if found.as_ref().map(|known| known.cost) != least {
            return Err(format!("problem {number}: {found:?} instead of {least:?}"));
        }
        if let Some(answer) = found {
            if answer.bound > answer.cost {
                return Err(format!(
                    "problem {number}: the bound is too high: {answer:?}"
                ));
            }
            looked += answer.looked;
            bounds += answer.bound;
        }
    }
    if (looked, bounds) == (39_438, 3669) {
        Ok(())
    } else {
        Err(format!("looked at {looked}, bounds {bounds}"))
    }
}
