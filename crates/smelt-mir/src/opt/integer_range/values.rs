//! What is known of the candidates of a body at one point of it.

use std::collections::BTreeMap;

use super::Value;

/// The value of each candidate at one point, by its position in
/// [`Candidates`](super::Candidates).
///
/// Of a candidate it does not name nothing is known. A block's entry names only
/// those that are still read after it: a long function has many locals, and few of
/// them are in use at any one place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Values(BTreeMap<usize, Option<Value>>);

impl Values {
    /// The value at `position`; `None` while it holds none on any path.
    pub(super) fn get(&self, position: usize) -> Option<Value> {
        self.0
            .get(&position)
            .copied()
            .unwrap_or_else(|| Some(Value::any()))
    }

    /// Notes the value at `position`.
    pub(super) fn set(&mut self, position: usize, value: Option<Value>) {
        self.0.insert(position, value);
    }

    /// Forgets the candidates whose position `keep` refuses.
    pub(super) fn retain(&mut self, keep: impl Fn(usize) -> bool) {
        self.0.retain(|position, _| keep(*position));
    }

    /// The candidates named, by position, each with its value.
    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = (usize, &mut Option<Value>)> {
        self.0
            .iter_mut()
            .map(|(position, value)| (*position, value))
    }

    /// `self` and `other` put together by `merge`, for those that both name.
    pub(super) fn merged(
        &self,
        other: &Self,
        merge: impl Fn(Option<Value>, Option<Value>) -> Option<Value>,
    ) -> Self {
        self.0
            .iter()
            .filter_map(|(position, value)| {
                let found = other.0.get(position)?;
                Some((*position, merge(*value, *found)))
            })
            .collect()
    }

    /// Whether every value `inner` allows is one that `self` allows.
    pub(super) fn cover(&self, inner: &Self) -> bool {
        self.0.iter().all(
            |(position, claimed)| match (claimed, inner.get(*position)) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(all), Some(some)) => all.contains(some),
            },
        )
    }
}

impl FromIterator<(usize, Option<Value>)> for Values {
    fn from_iter<I: IntoIterator<Item = (usize, Option<Value>)>>(values: I) -> Self {
        Self(values.into_iter().collect())
    }
}
