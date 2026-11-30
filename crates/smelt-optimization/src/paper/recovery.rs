//! Circuit recovery by coordinate restriction (§4, "Recovering one circuit").
//!
//! Take the subspace on the decided side of the target coordinate `i`. For each
//! `j != i` in turn, tentatively impose `v_j = 0` and keep the restriction exactly
//! when the side decision for the smaller subspace still finds a nonnegative vector
//! positive at `i`. A rejected restriction can never become feasible later, so the
//! final witnesses are positive on every unrestricted coordinate and the final
//! subspace is a line; its generator, oriented positive at `i`, is a nonnegative
//! circuit of the original subspace. Every trial restricts the *original* pair with
//! the full list of zeros.

use crate::arith::Rat;
use crate::lp::LpError;
use crate::paper::sides::{Side, SideOracle};
use crate::paper::subspace::SidePair;

/// A nonnegative circuit positive at the target coordinate, and the side it lies on.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Witness {
    /// `Primal` if the circuit lies in `C`, `Dual` if in `C^⊥`.
    pub side: Side,
    /// The circuit: nonnegative, positive at the target, inclusion-minimal support.
    pub vector: Vec<Rat>,
}

/// Recovers a witness circuit at `coord`.
///
/// # Errors
/// Errors of the side oracle, or [`LpError::Internal`] if the final restriction is
/// not a nonnegative line (which the paper's argument rules out).
pub fn recover_circuit(
    oracle: &dyn SideOracle,
    pair: &SidePair,
    coord: usize,
) -> Result<Witness, LpError> {
    let side = oracle.side(pair, coord)?;
    let oriented = match side {
        Side::Primal => pair.clone(),
        Side::Dual => pair.swapped(),
    };
    let mut zeros: Vec<usize> = Vec::new();
    for j in (0..pair.dim()).filter(|&j| j != coord) {
        let mut trial = zeros.clone();
        trial.push(j);
        if oracle.side(&oriented.restricted(&trial), coord)? == Side::Primal {
            zeros = trial;
        }
    }
    let basis = oriented.restricted(&zeros).primal_basis();
    let [generator] = basis.as_slice() else {
        return Err(LpError::Internal(format!(
            "circuit recovery ended with a {}-dimensional subspace",
            basis.len()
        )));
    };
    let vector: Vec<Rat> = if generator[coord].is_negative() {
        generator.iter().map(|v| -v).collect()
    } else {
        generator.clone()
    };
    if !vector[coord].is_positive() || vector.iter().any(Rat::is_negative) {
        return Err(LpError::Internal(
            "recovered generator is not a nonnegative witness".to_owned(),
        ));
    }
    Ok(Witness { side, vector })
}
