//! The shared cases of `proofs/cases/sharing.json`, which `AnTT` runs on
//! `Settled` and `Fewest`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::check::{Uses, settled};
use super::decide_tests::{compare, open_model};
use super::search::Cost;
use super::{Answer, Block, Body, Key, Name, Step};

/// The cases, as `AnTT` reads them.
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/cases/sharing.json"
));

/// The first number of a place that makes a value: no case has as many sites.
const FIRST_PLACE: usize = 1000;

/// The numbers of the names or sites of a case, in the order they are met.
#[derive(Default)]
struct Numbers(BTreeMap<String, usize>);

impl Numbers {
    /// The number of `text`.
    fn of(&mut self, text: &Value) -> Result<usize, String> {
        let known = text.as_str().ok_or_else(|| format!("{text} is no name"))?;
        let next = self.0.len();
        Ok(*self.0.entry(known.to_owned()).or_insert(next))
    }

    /// The numbers of a list of texts.
    fn all(&mut self, texts: &Value) -> Result<Vec<usize>, String> {
        items(texts)?.iter().map(|text| self.of(text)).collect()
    }
}

/// A case.
struct Case {
    /// Its functions.
    program: Vec<Body>,
    /// The names of each function that own.
    owners: Vec<BTreeSet<Name>>,
    /// How many names each function has.
    names: Vec<usize>,
    /// Its sites.
    sites: Numbers,
}

/// The items of an array of a case.
fn items(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{value} is not an array"))
}

/// A number of a case.
fn number(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .ok_or_else(|| format!("{value} is no number"))
}

/// One step. `places` counts the values made so far.
fn step(
    entry: &Value,
    names: &mut Numbers,
    sites: &mut Numbers,
    places: &mut usize,
) -> Result<Step, String> {
    let parts = items(entry)?;
    match (parts.first().and_then(Value::as_str), parts.get(1..)) {
        (Some("fresh"), Some([name])) => {
            *places = places.saturating_add(1);
            Ok(Step::Fresh {
                place: FIRST_PLACE.saturating_add(*places),
                name: names.of(name)?,
            })
        }
        (Some("change"), Some([name])) => Ok(Step::Change(names.of(name)?, Vec::new())),
        (Some("look"), Some([name])) => Ok(Step::Look(names.of(name)?, Vec::new())),
        (Some("site"), Some([site, to, from])) => Ok(Step::Site {
            site: sites.of(site)?,
            to: names.of(to)?,
            from: names.of(from)?,
        }),
        (Some("part"), Some([site, to, from])) => Ok(Step::Part {
            site: sites.of(site)?,
            to: names.of(to)?,
            from: names.of(from)?,
            path: vec![Key::Behind],
        }),
        (Some("ends"), Some([taken])) => Ok(Step::Ends(sites.all(taken)?.into())),
        (Some("call"), Some([function, args])) => Ok(Step::Call {
            function: number(function)?,
            args: names.all(args)?,
        }),
        _ => Err(format!("{entry:?} is not a step")),
    }
}

impl Case {
    /// Reads the functions of a case.
    fn read(functions: &Value) -> Result<Self, String> {
        let mut case = Self {
            program: Vec::new(),
            owners: Vec::new(),
            names: Vec::new(),
            sites: Numbers::default(),
        };
        for function in items(functions)? {
            let mut names = Numbers::default();
            if let Some(params) = function.get("params") {
                names.all(params)?;
            }
            let mut places = 0;
            let mut blocks = Vec::new();
            for block in items(&function["blocks"])? {
                let [steps, next] = items(block)? else {
                    return Err(format!("{block} is not a block"));
                };
                blocks.push(Block {
                    steps: items(steps)?
                        .iter()
                        .map(|entry| step(entry, &mut names, &mut case.sites, &mut places))
                        .collect::<Result<_, _>>()?,
                    next: items(next)?.iter().map(number).collect::<Result<_, _>>()?,
                });
            }
            case.owners
                .push(names.all(&function["owns"])?.into_iter().collect());
            case.names.push(names.0.len());
            case.program.push(Body { blocks });
        }
        Ok(case)
    }

    /// The answer in which `owners` own and `copies` copy.
    fn answer(&self, owners: &[BTreeSet<Name>], copies: &BTreeSet<usize>) -> Answer {
        Answer {
            owns: owners
                .iter()
                .zip(&self.names)
                .map(|(owning, count)| (0..*count).map(|name| owning.contains(&name)).collect())
                .collect(),
            copies: (0..self.sites.0.len())
                .map(|site| copies.contains(&site))
                .collect(),
        }
    }

    /// Every answer without a clash, as the sites that copy.
    fn valid(&self) -> Vec<BTreeSet<usize>> {
        let names: usize = self.names.iter().sum();
        let sites = self.sites.0.len();
        let chosen = |bits: usize, count: usize| {
            (0..count)
                .filter(move |index| bits >> index & 1 == 1)
                .collect::<BTreeSet<_>>()
        };
        let uses = Uses::of_all(&self.program);
        let mut found = Vec::new();
        for copying in 0..1_usize << sites {
            for owning in 0..1_usize << names {
                let mut rest = owning;
                let mut owners = Vec::new();
                for count in &self.names {
                    owners.push(chosen(rest, *count));
                    rest >>= count;
                }
                let copies = chosen(copying, sites);
                if settled(&self.program, &self.answer(&owners, &copies), &uses) {
                    found.push(copies);
                    break;
                }
            }
        }
        found
    }
}

/// Compares the least cost of a case with what it says, by trying every answer.
fn fewest(case: &mut Case, entry: &Value) -> Result<(), String> {
    let mut weights = vec![1; case.sites.0.len()];
    for (site, weight) in entry
        .get("weights")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let index = case.sites.of(&Value::from(site.as_str()))?;
        if let Some(known) = weights.get_mut(index) {
            *known = number(weight)?;
        }
    }
    let cost = |copies: &BTreeSet<usize>| -> usize {
        copies.iter().filter_map(|site| weights.get(*site)).sum()
    };
    let valid = case.valid();
    let least = valid.iter().map(cost).min();
    if least != Some(number(&entry["fewest"])?) {
        return Err(format!("the least cost is {least:?}"));
    }
    let model = open_model(case.program.clone(), &case.names, weights.len());
    let prices = weights.iter().map(|count| Cost::try_from(*count));
    let weight: Vec<Cost> = prices
        .collect::<Result<_, _>>()
        .map_err(|error| error.to_string())?;
    compare(&model, &weight).map(|_| ())?;
    for conflict in items(&entry["conflicts"])? {
        let sites = case.sites.all(&conflict[0])?;
        if !valid
            .iter()
            .all(|copies| sites.iter().any(|site| copies.contains(site)))
        {
            return Err(format!("{conflict} is no conflict"));
        }
    }
    Ok(())
}

#[test]
fn the_check_answers_the_shared_cases() -> Result<(), String> {
    let cases: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
    let mut wrong = Vec::new();
    let entries = cases.get("cases").ok_or("the file has no cases")?;
    for entry in items(entries)? {
        let mut case = Case::read(&entry["functions"])?;
        let copies = case.sites.all(&entry["copies"])?.into_iter().collect();
        let answer = case.answer(&case.owners, &copies);
        let found = if settled(&case.program, &answer, &Uses::of_all(&case.program)) {
            "valid"
        } else {
            "clash"
        };
        if Some(found) != entry["answer"].as_str() {
            wrong.push(format!("{}: {found}", entry["name"]));
        }
        if entry.get("fewest").is_some()
            && let Err(problem) = fewest(&mut case, entry)
        {
            wrong.push(format!("{}: {problem}", entry["name"]));
        }
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}
