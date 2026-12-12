use anyhow::Result;
use ntk_optimize::Goal;
use ntk_surrogate::{
    bayes::{self, Candidates, Options},
    GaussianProcess, Kernel, Sample,
};
fn kernel(mu: Option<f64>) -> Kernel {
    Kernel {
        length_scales: vec![0.8],
        signal_variance: 4.0,
        noise_variance: 0.,
        mean: mu,
    }
}
fn row(x: f64, y: f64) -> Sample {
    Sample {
        point: vec![x],
        value: y,
    }
}
#[test]
fn batched_posterior_matches_scalar_and_near_duplicate_refit() -> Result<()> {
    let rows = [row(0., 1.), row(1., 2.), row(1. + 1e-14, 2.)];
    let base = GaussianProcess::fit(&rows[..2], kernel(None))?;
    let updated = base.appended(rows[2].clone())?;
    let reference = GaussianProcess::fit(&rows, kernel(None))?;
    assert!(updated.jitter > 0.);
    let queries = vec![vec![0.1], vec![0.7], vec![0.1], vec![1.]];
    for (x, result) in queries.iter().zip(updated.predict_batch(&queries)?) {
        let expected = reference.predict(x)?;
        assert_eq!(expected.mean, result.mean);
        assert_eq!(expected.std_dev, result.std_dev);
    }
    assert!(updated.predict_batch(&[vec![1.], vec![f64::NAN]]).is_err());
    assert!(updated.predict_batch(&[vec![1., 2.]]).is_err());
    Ok(())
}
#[test]
fn noisy_gp_matches_scalar_conditional_normal() -> Result<()> {
    let mut k = kernel(Some(2.));
    k.noise_variance = 1.;
    let gp = GaussianProcess::fit(&[row(0., 7.)], k)?;
    let p = gp.predict(&[0.])?;
    assert!((p.mean - 6.).abs() < 1e-12);
    assert!((p.std_dev.powi(2) - 0.8).abs() < 1e-12);
    let far = gp.predict(&[100.])?;
    assert_eq!(far.mean, 2.);
    assert_eq!(far.std_dev, 2.);
    Ok(())
}
#[test]
fn kriging_reproduces_observations_and_accounts_for_unknown_mean() -> Result<()> {
    let gp = GaussianProcess::fit(&[row(0., 17.)], kernel(None))?;
    assert_eq!(gp.predict(&[1e6])?.mean, 17.);
    assert!((gp.predict(&[1e6])?.std_dev.powi(2) - 8.).abs() < 1e-12);
    let rows = [row(-1., 0.4), row(0.5, 2.), row(2., -3.)];
    let gp = GaussianProcess::fit(&rows, kernel(None))?;
    for s in rows {
        let p = gp.predict(&s.point)?;
        assert!((p.mean - s.value).abs() < 1e-12 && p.std_dev < 1e-7);
    }
    assert!(GaussianProcess::fit(&[row(0., 1.), row(-0., 2.)], kernel(None)).is_err());
    assert!(gp.predict(&[0., 1.]).is_err());
    Ok(())
}
#[test]
fn bayesian_search_has_exact_budget_no_repeats_and_observed_best() -> Result<()> {
    for goal in [Goal::Minimize, Goal::Maximize] {
        let o = Options {
            goal,
            initial: 3,
            evaluations: 8,
            candidates: 65,
            length_scale: 0.3,
        };
        let g = Candidates::new(&[[0., 1.]], &o)?;
        let sign = if matches!(goal, Goal::Minimize) {
            1.
        } else {
            -1.
        };
        let mut visited = std::collections::HashSet::new();
        let data = bayes::search(
            &g,
            &o,
            None,
            |p| {
                assert!(visited.insert(p[0].to_bits()));
                Ok(sign * (p[0] - 0.75).powi(2))
            },
            || Ok(()),
        )?;
        assert_eq!(visited.len(), 8);
        assert!((data.best.point[0] - 0.75).abs() <= 1. / 64.);
        assert_eq!(data.best.value, sign * (data.best.point[0] - 0.75).powi(2));
    }
    Ok(())
}
#[test]
fn cheap_bias_is_corrected_and_cancellation_propagates() -> Result<()> {
    let o = Options {
        initial: 2,
        evaluations: 8,
        candidates: 33,
        length_scale: 0.4,
        goal: Goal::Minimize,
    };
    let g = Candidates::new(&[[0., 1.]], &o)?;
    let low: Vec<_> = g
        .points()
        .iter()
        .map(|p| 20. + (p[0] - 0.45).powi(2))
        .collect();
    let r = bayes::search(&g, &o, Some(&low), |p| Ok((p[0] - 0.75).powi(2)), || Ok(()))?;
    assert!(r.best.value <= 1. / 32_f64.powi(2));
    assert!(r.best.value < 1.);
    assert!(bayes::search(
        &g,
        &o,
        None,
        |_| panic!("cancelled before solver call"),
        || anyhow::bail!("cancelled")
    )
    .is_err());
    assert!(bayes::search(&g, &o, None, |_| anyhow::bail!("failed solver"), || Ok(())).is_err());
    Ok(())
}

#[test]
fn target_improvement_matches_normal_integral() {
    use ntk_surrogate::bayes::target_improvement;
    for mean in [-2.0_f64, 0., 1.5] {
        let expected = (0..20000)
            .map(|i| {
                let x = -1. + (i as f64 + 0.5) / 10000.;
                (1. - x.abs()) * (-0.5 * (x - mean).powi(2)).exp()
                    / (2. * std::f64::consts::PI).sqrt()
                    / 10000.
            })
            .sum::<f64>();
        assert!((target_improvement(mean, 1., 0., 1.) - expected).abs() < 1e-8);
    }
    assert_eq!(target_improvement(2., 0., 2., 1.), 1.);
}
