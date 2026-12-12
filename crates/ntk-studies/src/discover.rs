//! Small, explicit symbolic grammar with dimensional filtering and PRESS scoring.
use super::*;
use nalgebra::{DMatrix, DVector};
use serde::Serialize;

type Dimension = [i16; 7];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    nodes: Vec<[f64; 2]>,
    input_dimension: Dimension,
    output_dimension: Dimension,
    allowed_coefficient_dimensions: Option<Vec<Dimension>>,
    max_complexity: usize,
    #[serde(default)]
    symbolic: bool,
    #[serde(default)]
    positive: bool,
    #[serde(default)]
    nondecreasing: bool,
    #[serde(default)]
    error_tolerance: f64,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Function {
    Power(i16),
    Log,
    Exp,
}

impl Function {
    fn value(self, x: f64) -> f64 {
        match self {
            Self::Power(k) => x.powi(k.into()),
            Self::Log => x.ln(),
            Self::Exp => x.exp(),
        }
    }
    fn complexity(self) -> usize {
        match self {
            Self::Power(0 | 1) => 1,
            Self::Power(k) => k.unsigned_abs() as usize + usize::from(k < 0),
            _ => 3,
        }
    }
}
#[derive(Serialize)]
struct Term {
    function: Function,
    coefficient: f64,
    coefficient_dimension: Dimension,
}

#[derive(Serialize)]
struct Candidate {
    terms: Vec<Term>,
    complexity: usize,
    cv_rmse: f64,
    fit_rmse: f64,
}

impl Job {
    fn dimension(&self, f: Function) -> Option<Dimension> {
        let k = match f {
            Function::Power(k) => k,
            _ if self.input_dimension == [0; 7] => 0,
            _ => return None,
        };
        let mut dim = self.output_dimension;
        for (v, input) in dim.iter_mut().zip(self.input_dimension) {
            *v = v.checked_sub(k.checked_mul(input)?)?;
        }
        self.allowed_coefficient_dimensions
            .as_ref()
            .is_none_or(|list| list.contains(&dim))
            .then_some(dim)
    }
    fn fit(&self, functions: &[Function], complexity: usize) -> Option<Candidate> {
        let n = self.nodes.len();
        if functions.len() + 1 >= n {
            return None;
        }
        let y = DVector::from_iterator(n, self.nodes.iter().map(|p| p[1]));
        let mut matrix = DMatrix::from_fn(n, functions.len(), |i, j| {
            functions[j].value(self.nodes[i][0])
        });
        let mut scale = Vec::new();
        for mut col in matrix.column_iter_mut() {
            let norm = col.norm();
            if !norm.is_finite() || norm == 0. {
                return None;
            }
            scale.push(norm);
            col /= norm;
        }
        let svd = matrix.clone().svd(true, true);
        let tol = svd.singular_values[0] * 1e-10;
        if svd.rank(tol) != functions.len() {
            return None;
        }
        let beta = svd.solve(&y, tol).ok()?;
        let residual = matrix * &beta - y;
        let u = svd.u?;
        let mut press = 0.;
        for (i, &r) in residual.iter().enumerate() {
            let divisor = 1. - u.row(i).norm_squared();
            if divisor <= 1e-10 {
                return None;
            }
            press += (r / divisor).powi(2);
        }
        if !press.is_finite() {
            return None;
        }
        let terms = functions
            .iter()
            .enumerate()
            .map(|(i, &function)| {
                Some(Term {
                    function,
                    coefficient: beta[i] / scale[i],
                    coefficient_dimension: self.dimension(function)?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let lo = self.nodes.first()?[0];
        let hi = self.nodes.last()?[0];
        let mut last = f64::NEG_INFINITY;
        for i in 0..=256 {
            let x = (lo + (hi - lo) * (i as f64 / 256.)).clamp(lo, hi);
            let value = terms
                .iter()
                .map(|t| t.coefficient * t.function.value(x))
                .sum::<f64>();
            if !value.is_finite()
                || self.positive && value <= 0.
                || self.nondecreasing && value < last
            {
                return None;
            }
            last = value;
        }
        Some(Candidate {
            terms,
            complexity,
            cv_rmse: (press / n as f64).sqrt(),
            fit_rmse: residual.norm() / (n as f64).sqrt(),
        })
    }
    pub(super) fn run(&self, cancel: &AtomicBool) -> Result<(Value, bool)> {
        ensure!(
            (4..=10_000).contains(&self.nodes.len())
                && self.nodes.windows(2).all(|p| p[0][0] < p[1][0])
                && (1..=16).contains(&self.max_complexity)
                && self.error_tolerance >= 0.,
            "invalid nodes, complexity or error tolerance"
        );
        let lo = self.nodes[0][0];
        let hi = self.nodes[self.nodes.len() - 1][0];
        ensure!((hi - lo).is_finite(), "invalid domain");
        let mut grammar = (0..=4).map(Function::Power).collect::<Vec<_>>();
        if self.symbolic {
            if lo > 0. || hi < 0. {
                grammar.push(Function::Power(-1));
            }
            if lo > 0. {
                grammar.push(Function::Log);
            }
            grammar.push(Function::Exp);
        }
        grammar.retain(|&f| self.dimension(f).is_some());
        let mut candidates = vec![];
        for bits in 1..1usize << grammar.len() {
            ensure!(!cancel.load(Ordering::Relaxed), "discovery cancelled");
            let functions = grammar
                .iter()
                .enumerate()
                .filter(|(i, _)| bits & (1 << i) != 0)
                .map(|(_, &f)| f)
                .collect::<Vec<_>>();
            let complexity =
                functions.iter().map(|f| f.complexity()).sum::<usize>() + functions.len() - 1;
            if complexity <= self.max_complexity {
                if let Some(fit) = self.fit(&functions, complexity) {
                    candidates.push(fit);
                }
            }
        }
        let count = candidates.len();
        ensure!(
            count > 0,
            "no dimensionally and physically admissible identifiable expressions"
        );
        candidates.sort_by(|a, b| {
            a.complexity
                .cmp(&b.complexity)
                .then(a.cv_rmse.total_cmp(&b.cv_rmse))
        });
        let mut best = f64::INFINITY;
        candidates.retain(|c| {
            if c.cv_rmse < best {
                best = c.cv_rmse;
                true
            } else {
                false
            }
        });
        let chosen = candidates
            .iter()
            .position(|v| v.cv_rmse <= best + self.error_tolerance)
            .context("invalid selection")?;
        Ok((
            json!({"kind":"discover","report":{"front":candidates,"selected_index":chosen,
            "eligible_count":count,"domain":[lo,hi],"constraint_grid_size":257}}),
            true,
        ))
    }
}
