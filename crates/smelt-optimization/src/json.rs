//! Serde types for the shared fixture and certificate JSON (`CONVENTIONS.md`).
//!
//! Every number is an exact rational string; tropical entries may also be `"-inf"`.
//! Unknown fields (fixture tags, notes, extra `expect` keys) are ignored.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::arith::Rat;

/// An LP fixture: maximize `c^T x` subject to `A x <= b`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LpInstance {
    /// Fixture name.
    #[serde(default)]
    pub name: String,
    /// Number of variables.
    pub n: usize,
    /// Number of constraints.
    pub m: usize,
    /// Constraint rows.
    #[serde(rename = "A")]
    pub a: Vec<Vec<Rat>>,
    /// Right-hand side.
    pub b: Vec<Rat>,
    /// Objective.
    pub c: Vec<Rat>,
    /// Expected outcome, if recorded.
    #[serde(default)]
    pub expect: Option<LpResult>,
}

/// An LP outcome with its certificate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
#[expect(
    clippy::exhaustive_enums,
    reason = "the three LP outcomes of the shared format"
)]
pub enum LpResult {
    /// `{"status":"optimal","x","y","value"}`.
    Optimal {
        /// Primal point.
        x: Vec<Rat>,
        /// Dual multipliers.
        y: Vec<Rat>,
        /// Optimal value.
        value: Rat,
        /// Whether the producer claims `b - A x + y > 0` (checked when true).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        strictly_complementary: bool,
    },
    /// `{"status":"infeasible","y"}`.
    Infeasible {
        /// Farkas multipliers.
        y: Vec<Rat>,
    },
    /// `{"status":"unbounded","x","d"}`.
    Unbounded {
        /// Feasible point.
        x: Vec<Rat>,
        /// Improving ray.
        d: Vec<Rat>,
    },
}

/// A game vertex.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VertexJson {
    /// Vertex id.
    pub id: usize,
    /// `"max"`, `"min"` or `"random"`.
    pub owner: String,
    /// Priority (parity objectives).
    #[serde(default)]
    pub priority: Option<u64>,
}

/// A game edge.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EdgeJson {
    /// Source vertex.
    pub from: usize,
    /// Target vertex.
    pub to: usize,
    /// Weight (defaults to `0`).
    #[serde(default)]
    pub weight: Option<Rat>,
    /// Probability (random sources only).
    #[serde(default)]
    pub prob: Option<Rat>,
}

/// A game fixture.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct GameInstance {
    /// Fixture name.
    #[serde(default)]
    pub name: String,
    /// `meanpayoff`, `discounted`, `parity`, `reachability`, `safety`, `stochastic_reach`.
    pub objective: String,
    /// Vertices.
    pub vertices: Vec<VertexJson>,
    /// Edges.
    pub edges: Vec<EdgeJson>,
    /// Discount factor for `discounted`.
    #[serde(default)]
    pub lambda: Option<Rat>,
    /// Target set (reachability), or the safe set (safety).
    #[serde(default)]
    pub target: Option<Vec<usize>>,
    /// Expected outcome, if recorded.
    #[serde(default)]
    pub expect: Option<GameResult>,
}

/// Game certificate: `bellman`, `gain_bias` (with both biases) or `parity_regions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct GameCertificateJson {
    /// Certificate kind.
    pub kind: String,
    /// Lower bias (`gain_bias`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_lower: Option<Vec<Rat>>,
    /// Upper bias (`gain_bias`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_upper: Option<Vec<Rat>>,
}

/// Values, positional strategies (successor per owned vertex) and a certificate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct GameResult {
    /// Value per vertex id (as a string key).
    pub values: BTreeMap<String, Rat>,
    /// Max's successor per Max vertex.
    #[serde(default)]
    pub strategy_max: BTreeMap<String, usize>,
    /// Min's successor per Min vertex.
    #[serde(default)]
    pub strategy_min: BTreeMap<String, usize>,
    /// Certificate.
    pub certificate: GameCertificateJson,
}

impl GameResult {
    /// Builds a result.
    #[must_use]
    pub const fn new(
        values: BTreeMap<String, Rat>,
        strategy_max: BTreeMap<String, usize>,
        strategy_min: BTreeMap<String, usize>,
        certificate: GameCertificateJson,
    ) -> Self {
        Self {
            values,
            strategy_max,
            strategy_min,
            certificate,
        }
    }
}

impl GameCertificateJson {
    /// Builds a certificate record.
    #[must_use]
    pub const fn new(kind: String, h_lower: Option<Vec<Rat>>, h_upper: Option<Vec<Rat>>) -> Self {
        Self {
            kind,
            h_lower,
            h_upper,
        }
    }
}

/// A rational or `-inf`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a tropical scalar is finite or minus infinity"
)]
pub enum TropEntry {
    /// `-inf`.
    NegInf,
    /// A finite rational.
    Finite(Rat),
}

impl TropEntry {
    /// `None` for `-inf`.
    #[must_use]
    pub fn finite(&self) -> Option<Rat> {
        match self {
            Self::NegInf => None,
            Self::Finite(value) => Some(value.clone()),
        }
    }
}

impl From<Option<Rat>> for TropEntry {
    fn from(value: Option<Rat>) -> Self {
        value.map_or(Self::NegInf, Self::Finite)
    }
}

impl fmt::Display for TropEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegInf => f.write_str("-inf"),
            Self::Finite(value) => fmt::Display::fmt(value, f),
        }
    }
}

impl Serialize for TropEntry {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for TropEntry {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == "-inf" {
            return Ok(Self::NegInf);
        }
        text.parse()
            .map(Self::Finite)
            .map_err(serde::de::Error::custom)
    }
}

/// A tropical fixture.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TropicalInstance {
    /// Fixture name.
    #[serde(default)]
    pub name: String,
    /// Number of rows.
    pub m: usize,
    /// Number of coordinates.
    pub n: usize,
    /// Left-hand matrix.
    #[serde(rename = "A")]
    pub a: Vec<Vec<TropEntry>>,
    /// Right-hand matrix.
    #[serde(rename = "B")]
    pub b: Vec<Vec<TropEntry>>,
    /// Expected outcome, if recorded.
    #[serde(default)]
    pub expect: Option<TropicalResult>,
}

/// A tropical outcome: `feasible` iff every coordinate is finite.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TropicalResult {
    /// `"feasible"` or `"infeasible"`.
    pub status: String,
    /// The solution, `-inf` where no solution is finite.
    pub x: Vec<TropEntry>,
    /// For each `-inf` coordinate `i`: Min's row choice at each coordinate reachable
    /// from `i` (coordinate id → row index, both as JSON keys/values).
    #[serde(default)]
    pub certificates: BTreeMap<String, BTreeMap<String, usize>>,
}

impl TropicalResult {
    /// Builds a result, deriving the status from `x`.
    #[must_use]
    pub fn new(x: Vec<TropEntry>, certificates: BTreeMap<String, BTreeMap<String, usize>>) -> Self {
        let status = if x.contains(&TropEntry::NegInf) {
            "infeasible"
        } else {
            "feasible"
        };
        Self {
            status: status.to_owned(),
            x,
            certificates,
        }
    }
}
