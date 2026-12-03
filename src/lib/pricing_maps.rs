use crate::constants::{
    CALL_DELTA, CALL_GAMMA, CALL_PRICE, CALL_THETA, DENSITY, PUT_DELTA, PUT_GAMMA, PUT_PRICE,
    PUT_THETA, RISK_MEASURES,
};
use crate::constraints::{
    check_cgmy_parameters, check_cgmyse_parameters, check_heston_parameters,
    check_merton_parameters, throw_no_convergence_error, CFParameters, CGMYParameters,
    CGMYSEParameters, ErrorType, HestonParameters, MertonParameters, ParameterError,
    CGMYSE_CONSTRAINTS, CGMY_CONSTRAINTS, HESTON_CONSTRAINTS, MERTON_CONSTRAINTS,
};

use fang_oost_option::option_pricing;
use num_complex::Complex;
use rayon::prelude::*;
use serde_derive::{Deserialize, Serialize};

/// Gets indicators for which sensitivity
/// to retrieve
/// # Examples
///
/// ```
/// extern crate utils;
/// use utils::pricing_maps;
/// # fn main() {
/// let sensitivity = pricing_maps::get_fn_indicators(
///     "put",
///     "price"
/// ).unwrap();
/// # }
/// ```
pub fn get_fn_indicators(option_type: &str, sensitivity: &str) -> Result<i32, ParameterError> {
    let combine_types = format!("{}_{}", option_type, sensitivity);
    match combine_types.as_str() {
        "put_price" => Ok(PUT_PRICE),
        "call_price" => Ok(CALL_PRICE),
        "put_delta" => Ok(PUT_DELTA),
        "call_delta" => Ok(CALL_DELTA),
        "put_gamma" => Ok(PUT_GAMMA),
        "call_gamma" => Ok(CALL_GAMMA),
        "put_theta" => Ok(PUT_THETA),
        "call_theta" => Ok(CALL_THETA),
        "density_" => Ok(DENSITY),
        "riskmetric_" => Ok(RISK_MEASURES),
        _ => Err(ParameterError::new(&ErrorType::FunctionError(
            combine_types,
        ))),
    }
}

fn get_cgmy_cf(
    cf_parameters: &CGMYParameters,
    maturity: f64,
    rate: f64,
) -> Result<(impl Fn(&Complex<f64>) -> Complex<f64>, f64), ParameterError> {
    check_cgmy_parameters(&cf_parameters, &CGMY_CONSTRAINTS)?;
    let CGMYParameters {
        c,
        g,
        m,
        y,
        sigma,
        v0,
        speed,
        eta_v,
        rho,
    } = cf_parameters;
    let cf_inst = cf_functions::cgmy::cgmy_time_change_cf(
        maturity, rate, *c, *g, *m, *y, *sigma, *v0, *speed, *eta_v, *rho,
    );
    let vol = cf_functions::cgmy::cgmy_diffusion_vol(*sigma, *c, *g, *m, *y, maturity);
    Ok((cf_inst, vol))
}
fn get_cgmyse_cf(
    cf_parameters: &CGMYSEParameters,
    maturity: f64,
    rate: f64,
) -> Result<(impl Fn(&Complex<f64>) -> Complex<f64>, f64), ParameterError> {
    check_cgmyse_parameters(&cf_parameters, &CGMYSE_CONSTRAINTS)?;
    let num_steps = 256; //
    let CGMYSEParameters {
        c,
        g,
        m,
        y,
        sigma,
        v0,
        speed,
        eta_v,
        //rho,
    } = cf_parameters;
    let cf_inst = cf_functions::cgmy::cgmyse_time_change_cf(
        maturity, rate, *c, *g, *m, *y, *sigma, *v0, *speed, *eta_v, num_steps,
    );
    let vol = cgmyse_log_price_vol(*c, *g, *m, *y, *sigma, *v0, *speed, maturity);
    Ok((cf_inst, vol))
}
fn get_merton_cf(
    cf_parameters: &MertonParameters,
    maturity: f64,
    rate: f64,
) -> Result<(impl Fn(&Complex<f64>) -> Complex<f64>, f64), ParameterError> {
    check_merton_parameters(&cf_parameters, &MERTON_CONSTRAINTS)?;
    let MertonParameters {
        lambda,
        mu_l,
        sig_l,
        sigma,
        v0,
        speed,
        eta_v,
        rho,
    } = cf_parameters;
    let cf_inst = cf_functions::merton::merton_time_change_cf(
        maturity, rate, *lambda, *mu_l, *sig_l, *sigma, *v0, *speed, *eta_v, *rho,
    );
    let vol = cf_functions::merton::jump_diffusion_vol(*sigma, *lambda, *mu_l, *sig_l, maturity);
    Ok((cf_inst, vol))
}

fn get_heston_cf(
    cf_parameters: &HestonParameters,
    maturity: f64,
    rate: f64,
) -> Result<(impl Fn(&Complex<f64>) -> Complex<f64>, f64), ParameterError> {
    check_heston_parameters(&cf_parameters, &HESTON_CONSTRAINTS)?;
    let HestonParameters {
        sigma,
        v0,
        speed,
        eta_v,
        rho,
    } = cf_parameters;
    let cf_inst = cf_functions::gauss::heston_cf(maturity, rate, *sigma, *v0, *speed, *eta_v, *rho);
    Ok((cf_inst, sigma * maturity.sqrt()))
}

pub(crate) fn get_max_strike(asset: f64, option_scale: f64, vol: f64) -> f64 {
    (option_scale * vol).exp() * asset
}

///Multiplier applied to the log distance of the requested strikes when they reach further out
///than the model does, so that the extreme strike sits well inside the inversion domain.
const STRIKE_DOMAIN_MARGIN: f64 = 2.0;
///The step of the discrete "u" grid is pi over the width of the domain, so a degenerate model
///(no jump activity and sigma = 0) or a single strike equal to the asset must not collapse it.
const MIN_LOG_DOMAIN_HALF_WIDTH: f64 = 1e-3;

///Upper end of the strike domain of the inversion.
///
///The inversion integrates over the log price domain [asset e^-hw, asset e^hw] where
///hw = log(max_strike/asset), since the lower end is taken as min_strike = asset^2/max_strike.
///The domain therefore has to cover both the region where the model has density, the
///option_scale * vol term, and every requested strike, the second term: a strike outside the
///domain is extrapolated and comes back negative or outside its no arbitrage bounds, while a
///domain much wider than the model spends the discrete "u" points where the density is zero.
pub(crate) fn get_domain_max_strike(
    asset: f64,
    option_scale: f64,
    vol: f64,
    strikes: &[f64],
) -> f64 {
    let model_half_width = option_scale * vol;
    let strike_half_width = strikes
        .iter()
        .filter(|strike| **strike > 0.0)
        .fold(0.0f64, |half_width, strike| {
            half_width.max((strike / asset).ln().abs())
        });
    model_half_width
        .max(STRIKE_DOMAIN_MARGIN * strike_half_width)
        .max(MIN_LOG_DOMAIN_HALF_WIDTH)
        .exp()
        * asset
}

///Expectation of the accumulated clock E[tau_t] of the self-exciting model.
///
///The clock obeys dv = (speed - k_hat v) ds + eta_v z N with
///k_hat = speed + eta_v int z mu(dz), hence d E[v_s]/ds = speed (1 - E[v_s]) and
///E[v_s] = 1 + (v0 - 1) e^{-speed s}.  Without mean reversion the clock just runs at v0.
fn expected_clock(v0: f64, speed: f64, maturity: f64) -> f64 {
    if speed <= 0.0 {
        v0 * maturity
    } else {
        maturity + (v0 - 1.0) * (1.0 - (-speed * maturity).exp()) / speed
    }
}

///Standard deviation of the log price under the self-exciting model, which is the quantity the
///truncation range of the inversion is built from.
///
///This is deliberately not cf_functions::cgmy::cgmy_diffusion_vol, which is the right answer for
///the plain CGMY model (where sigma is the coefficient of a diffusion and the CGMY process enters
///with unit coefficient) but not here: this model has no diffusion at all, sigma multiplies the
///CGMY process (cgmy_log_risk_neutral_cf is called with sigma_1 = 0.0), so sigma scales the jump
///term rather than adding a variance to it.  Adding sigma^2 inflates the range several fold
///whenever g and m are large, 0.388 instead of 0.058 for c = 0.5, g = m = 10, y = 0.5 and
///sigma = 0.35, which leaves the inversion too few discrete "u" points per standard deviation to
///resolve strikes that are several standard deviations away.
fn cgmyse_log_price_vol(
    c: f64,
    g: f64,
    m: f64,
    y: f64,
    sigma: f64,
    v0: f64,
    speed: f64,
    maturity: f64,
) -> f64 {
    //square root of the second moment of a unit CGMY process over one unit of clock
    let jump_vol = cf_functions::cgmy::cgmy_diffusion_vol(0.0, c, g, m, y, 1.0);
    sigma.abs() * jump_vol * expected_clock(v0, speed, maturity).max(0.0).sqrt()
}

///Results are non-finite (nan or infinity) when the parameters make the truncated
///inversion range overflow, for example a CGMY y that is too close to two.
///Serializing those values would silently return nulls to the client.
fn check_risk_metric(
    result: cf_dist_utils::RiskMetric,
) -> Result<cf_dist_utils::RiskMetric, ParameterError> {
    if !result.value_at_risk.is_finite() || !result.expected_shortfall.is_finite() {
        return Err(ParameterError::new(&ErrorType::NumericalError(
            "the risk measures could not be computed for the given parameters".to_string(),
        )));
    }
    Ok(result)
}

fn ensure_finite(values: Vec<GraphElement>) -> Result<Vec<GraphElement>, ParameterError> {
    let bad = values.iter().any(|element| {
        !element.value.is_finite()
            || element
                .iv
                .map(|implied_vol| !implied_vol.is_finite())
                .unwrap_or(false)
    });
    if bad {
        return Err(ParameterError::new(&ErrorType::NumericalError(
            "the characteristic function could not be inverted for the given parameters"
                .to_string(),
        )));
    }
    Ok(values)
}
pub fn get_option_results_as_json(
    fn_choice: i32,
    include_iv: bool,
    cf_parameters: &CFParameters,
    option_scale: f64,
    num_u: usize,
    asset: f64,
    maturity: f64,
    rate: f64,
    strikes: &[f64],
) -> Result<Vec<GraphElement>, ParameterError> {
    let results = match cf_parameters {
        CFParameters::CGMY(cf_params) => {
            let (cf_inst, vol) = get_cgmy_cf(cf_params, maturity, rate)?;
            let max_strike = get_domain_max_strike(asset, option_scale, vol, strikes);
            get_option_results(
                fn_choice, include_iv, num_u, asset, rate, maturity, &strikes, max_strike, &cf_inst,
            )
        }
        CFParameters::CGMYSE(cf_params) => {
            let (cf_inst, vol) = get_cgmyse_cf(cf_params, maturity, rate)?;
            let max_strike = get_domain_max_strike(asset, option_scale, vol, strikes);
            get_option_results(
                fn_choice, include_iv, num_u, asset, rate, maturity, &strikes, max_strike, &cf_inst,
            )
        }
        CFParameters::Merton(cf_params) => {
            let (cf_inst, vol) = get_merton_cf(cf_params, maturity, rate)?;
            let max_strike = get_domain_max_strike(asset, option_scale, vol, strikes);
            get_option_results(
                fn_choice, include_iv, num_u, asset, rate, maturity, &strikes, max_strike, &cf_inst,
            )
        }
        CFParameters::Heston(cf_params) => {
            let (cf_inst, vol) = get_heston_cf(cf_params, maturity, rate)?;
            let max_strike = get_domain_max_strike(asset, option_scale, vol, strikes);
            get_option_results(
                fn_choice, include_iv, num_u, asset, rate, maturity, &strikes, max_strike, &cf_inst,
            )
        }
    };
    results.and_then(ensure_finite)
}

pub fn get_density_results_as_json(
    cf_parameters: &CFParameters,
    density_scale: f64,
    num_u: usize,
    maturity: f64,
    rate: f64,
) -> Result<Vec<GraphElement>, ParameterError> {
    let results = match cf_parameters {
        CFParameters::CGMY(cf_params) => {
            let (cf_inst, vol) = get_cgmy_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            get_density_results(num_u, x_max_density, &cf_inst)
        }
        CFParameters::CGMYSE(cf_params) => {
            let (cf_inst, vol) = get_cgmyse_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            get_density_results(num_u, x_max_density, &cf_inst)
        }
        CFParameters::Merton(cf_params) => {
            let (cf_inst, vol) = get_merton_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            get_density_results(num_u, x_max_density, &cf_inst)
        }
        CFParameters::Heston(cf_params) => {
            let (cf_inst, vol) = get_heston_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            get_density_results(num_u, x_max_density, &cf_inst)
        }
    };
    results.and_then(ensure_finite)
}

pub fn get_risk_measure_results_as_json(
    cf_parameters: &CFParameters,
    density_scale: f64,
    num_u: usize,
    maturity: f64,
    rate: f64,
    quantile: f64,
) -> Result<cf_dist_utils::RiskMetric, ParameterError> {
    match cf_parameters {
        CFParameters::CGMY(cf_params) => {
            let (cf_inst, vol) = get_cgmy_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            let result = get_risk_measure_results(num_u, x_max_density, quantile, &cf_inst)?;
            check_risk_metric(result)
        }
        CFParameters::CGMYSE(cf_params) => {
            let (cf_inst, vol) = get_cgmyse_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            let result = get_risk_measure_results(num_u, x_max_density, quantile, &cf_inst)?;
            check_risk_metric(result)
        }
        CFParameters::Merton(cf_params) => {
            let (cf_inst, vol) = get_merton_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            let result = get_risk_measure_results(num_u, x_max_density, quantile, &cf_inst)?;
            check_risk_metric(result)
        }
        CFParameters::Heston(cf_params) => {
            let (cf_inst, vol) = get_heston_cf(cf_params, maturity, rate)?;
            let x_max_density = vol * density_scale;
            let result = get_risk_measure_results(num_u, x_max_density, quantile, &cf_inst)?;
            check_risk_metric(result)
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct GraphElement {
    pub at_point: f64,
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")] //skip when iv is not provided
    pub iv: Option<f64>,
}

fn density_as_json(
    values: impl IndexedParallelIterator<Item = fang_oost::GraphElement>,
) -> Vec<GraphElement> {
    values
        .map(|fang_oost::GraphElement { x, value }| GraphElement {
            at_point: x,
            value,
            iv: None,
        })
        .collect::<Vec<_>>()
}

fn graph_no_iv_as_json(
    values: impl IndexedParallelIterator<Item = fang_oost::GraphElement>,
) -> Vec<GraphElement> {
    values
        .map(|fang_oost::GraphElement { x, value }| GraphElement {
            at_point: x,
            value,
            iv: None,
        })
        .collect::<Vec<_>>()
}
fn graph_iv_as_json<T>(
    values: impl IndexedParallelIterator<Item = fang_oost::GraphElement>,
    iv_fn: T,
) -> Result<Vec<GraphElement>, ParameterError>
where
    T: Fn(f64, f64) -> Result<f64, f64> + std::marker::Sync + std::marker::Send,
{
    values
        .map(|fang_oost::GraphElement { x, value }| {
            iv_fn(value, x)
                .map(|iv| GraphElement {
                    at_point: x,
                    value,
                    iv: Some(iv),
                })
                .map_err(|_err| throw_no_convergence_error())
        })
        .collect()
}

fn call_iv_as_json(
    values: impl IndexedParallelIterator<Item = fang_oost::GraphElement>,
    asset: f64,
    rate: f64,
    maturity: f64,
) -> Result<Vec<GraphElement>, ParameterError> {
    graph_iv_as_json(values, &|price, strike| {
        black_scholes::call_iv(price, asset, strike, rate, maturity)
    })
}
fn put_iv_as_json(
    values: impl IndexedParallelIterator<Item = fang_oost::GraphElement>,
    asset: f64,
    rate: f64,
    maturity: f64,
) -> Result<Vec<GraphElement>, ParameterError> {
    graph_iv_as_json(values, &|price, strike| {
        black_scholes::put_iv(price, asset, strike, rate, maturity)
    })
}

const NUM_X: usize = 128;
fn adjust_density<T>(num_u: usize, x_max: f64, cf: T) -> Vec<GraphElement>
where
    T: Fn(&Complex<f64>) -> Complex<f64> + std::marker::Sync + std::marker::Send,
{
    let x_min = -x_max;
    density_as_json(cf_dist_utils::get_pdf(NUM_X, num_u, x_min, x_max, &cf))
}

fn get_option_results<S>(
    fn_choice: i32,
    include_iv: bool,
    num_u: usize,
    asset: f64,
    rate: f64,
    maturity: f64,
    strikes: &[f64],
    max_strike: f64,
    inst_cf: S,
) -> Result<Vec<GraphElement>, ParameterError>
where
    S: Fn(&Complex<f64>) -> Complex<f64> + std::marker::Sync + std::marker::Send,
{
    match fn_choice {
        CALL_PRICE => {
            let prices = option_pricing::fang_oost_call_price(
                num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
            );
            if include_iv {
                call_iv_as_json(prices, asset, rate, maturity)
            } else {
                Ok(graph_no_iv_as_json(prices))
            }
        }
        PUT_PRICE => {
            let prices = option_pricing::fang_oost_put_price(
                num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
            );
            if include_iv {
                put_iv_as_json(prices, asset, rate, maturity)
            } else {
                Ok(graph_no_iv_as_json(prices))
            }
        }
        CALL_DELTA => Ok(graph_no_iv_as_json(option_pricing::fang_oost_call_delta(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        ))),
        PUT_DELTA => Ok(graph_no_iv_as_json(option_pricing::fang_oost_put_delta(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        ))),
        CALL_GAMMA => Ok(graph_no_iv_as_json(option_pricing::fang_oost_call_gamma(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        ))),
        PUT_GAMMA => Ok(graph_no_iv_as_json(option_pricing::fang_oost_put_gamma(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        ))),
        CALL_THETA => Ok(graph_no_iv_as_json(option_pricing::fang_oost_call_theta(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        ))),
        PUT_THETA => Ok(graph_no_iv_as_json(option_pricing::fang_oost_put_theta(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        ))),
        _ => Err(ParameterError::new(&ErrorType::FunctionError(format!(
            "{}",
            fn_choice
        )))),
    }
}

fn get_density_results(
    num_u: usize,
    x_max_density: f64,
    inst_cf: &(impl Fn(&Complex<f64>) -> Complex<f64> + std::marker::Sync),
) -> Result<Vec<GraphElement>, ParameterError> {
    Ok(adjust_density(num_u, x_max_density, &inst_cf))
}
const MAX_SIMS: usize = 100;
const PRECISION: f64 = 0.0000001;

fn get_risk_measure_results(
    num_u: usize,
    x_max_density: f64,
    quantile: f64,
    inst_cf: &(impl Fn(&Complex<f64>) -> Complex<f64> + std::marker::Sync),
) -> Result<cf_dist_utils::RiskMetric, cf_dist_utils::ValueAtRiskError> {
    cf_dist_utils::get_expected_shortfall_and_value_at_risk(
        quantile,
        num_u,
        -x_max_density,
        x_max_density,
        MAX_SIMS,
        PRECISION,
        &inst_cf,
    )
}

#[cfg(test)]
mod tests {
    use crate::pricing_maps::*;
    use approx::*;
    use rand::{distributions::Distribution, distributions::Uniform, rngs::StdRng, SeedableRng};
    #[test]
    fn get_fn_indicators_gets_match() {
        let model = get_fn_indicators("put", "price").unwrap();
        assert_eq!(model, PUT_PRICE);
    }
    fn get_rng_seed(seed: u64) -> StdRng {
        SeedableRng::seed_from_u64(seed)
    }
    fn get_over_region(lower: f64, upper: f64, rand: f64) -> f64 {
        lower + (upper - lower) * rand
    }
    #[test]
    fn test_many_inputs() {
        let mut rng_seed = get_rng_seed(42);
        let uniform = Uniform::new(0.0f64, 1.0);
        let asset = 178.46;
        let num_u = 256;
        let strikes = vec![
            95.0, 130.0, 150.0, 160.0, 165.0, 170.0, 175.0, 185.0, 190.0, 195.0, 200.0, 210.0,
            240.0, 250.0,
        ];
        let maturity = 0.86;
        let rate = 0.02;
        let max_strike = 5000.0;
        let num_total: usize = 10000;
        let mut num_bad: usize = 0;
        (0..num_total).for_each(|_| {
            let lambda_sim = get_over_region(
                MERTON_CONSTRAINTS.lambda.lower,
                MERTON_CONSTRAINTS.lambda.upper,
                uniform.sample(&mut rng_seed),
            );
            let mu_l_sim = get_over_region(
                MERTON_CONSTRAINTS.mu_l.lower,
                MERTON_CONSTRAINTS.mu_l.upper,
                uniform.sample(&mut rng_seed),
            );
            let sig_l_sim = get_over_region(
                MERTON_CONSTRAINTS.sig_l.lower,
                MERTON_CONSTRAINTS.sig_l.upper,
                uniform.sample(&mut rng_seed),
            );
            let sigma_sim = get_over_region(
                MERTON_CONSTRAINTS.sigma.lower,
                MERTON_CONSTRAINTS.sigma.upper,
                uniform.sample(&mut rng_seed),
            );
            let v0_sim = get_over_region(
                MERTON_CONSTRAINTS.v0.lower,
                MERTON_CONSTRAINTS.v0.upper,
                uniform.sample(&mut rng_seed),
            );
            let speed_sim = get_over_region(
                MERTON_CONSTRAINTS.speed.lower,
                MERTON_CONSTRAINTS.speed.upper,
                uniform.sample(&mut rng_seed),
            );
            let eta_v_sim = get_over_region(
                MERTON_CONSTRAINTS.eta_v.lower,
                MERTON_CONSTRAINTS.eta_v.upper,
                uniform.sample(&mut rng_seed),
            );
            let rho_sim = get_over_region(
                MERTON_CONSTRAINTS.rho.lower,
                MERTON_CONSTRAINTS.rho.upper,
                uniform.sample(&mut rng_seed),
            );

            let inst_cf = cf_functions::merton::merton_time_change_cf(
                maturity, rate, lambda_sim, mu_l_sim, sig_l_sim, sigma_sim, v0_sim, speed_sim,
                eta_v_sim, rho_sim,
            );
            let opt_prices = option_pricing::fang_oost_call_price(
                num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
            );

            let result = opt_prices.find_any(|fang_oost::GraphElement { value, .. }| {
                value.is_nan() || value.is_infinite()
            });

            match result {
                Some(_x) => num_bad += 1,
                _ => {}
            };
        });
        let bad_rate = (num_bad as f64) / (num_total as f64);
        println!("Bad rate: {}", bad_rate);
        assert_eq!(bad_rate, 0.0);
    }
    #[test]
    fn for_some_extreme_values() {
        let asset = 223.4000;
        let rate = 0.0247;
        let maturity = 0.7599;
        let eta_v = 1.3689;
        let lambda = 0.0327;
        let mu_l = -0.3571;
        let rho = -0.0936;
        let sig_l = 0.5876;
        let sigma = 0.2072;
        let speed = 0.87;
        let v0 = 1.2104;
        let max_strike = get_max_strike(
            asset,
            10.0,
            cf_functions::merton::jump_diffusion_vol(sigma, lambda, mu_l, sig_l, maturity),
        );

        let strikes = vec![
            85.0, 90.0, 100.0, 110.0, 120.0, 125.0, 130.0, 135.0, 140.0, 145.0, 150.0, 155.0,
            160.0, 165.0, 170.0, 175.0, 180.0, 185.0, 190.0, 195.0, 200.0, 205.0, 210.0, 215.0,
            220.0, 225.0, 230.0, 235.0, 240.0, 245.0, 250.0, 255.0, 260.0, 265.0, 270.0, 275.0,
            280.0, 285.0, 290.0, 295.0, 300.0, 310.0, 320.0, 330.0, 340.0,
        ];
        let inst_cf = cf_functions::merton::merton_time_change_cf(
            maturity, rate, lambda, mu_l, sig_l, sigma, v0, speed, eta_v, rho,
        );
        let num_u = 256;
        let prices = option_pricing::fang_oost_call_price(
            num_u, asset, &strikes, max_strike, rate, maturity, &inst_cf,
        );
        let result = call_iv_as_json(prices, asset, rate, maturity);
        assert!(result.is_ok());
    }
    #[test]
    fn get_fn_indicators_no_match() {
        assert_eq!(
            get_fn_indicators(&"something".to_string(), &"somethingelse".to_string())
                .unwrap_err()
                .to_string(),
            "Function indicator something_somethingelse does not exist."
        );
    }
    #[test]
    fn test_cgmy_price_1() {
        //https://mpra.ub.uni-muenchen.de/8914/4/MPRA_paper_8914.pdf pg 18
        //S0 = 100, K = 100, r = 0.1, q = 0, C = 1, G = 5, M = 5, T = 1, Y=0.5
        let parameters = CGMYParameters {
            sigma: 0.0,
            c: 1.0,
            g: 5.0,
            m: 5.0,
            y: 0.5,
            speed: 0.0,
            v0: 1.0,
            eta_v: 0.0,
            rho: 0.0,
        };

        let strikes = vec![100.0];
        let num_u: usize = 256;
        let t = 1.0;
        let rate = 0.1;
        let asset = 100.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            true,
            &CFParameters::CGMY(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        assert_abs_diff_eq!(results[0].value, 19.812948843, epsilon = 0.00001);
    }
    #[test]
    fn test_cgmy_price_2() {
        //https://mpra.ub.uni-muenchen.de/8914/4/MPRA_paper_8914.pdf pg 18
        //S0 = 100, K = 100, r = 0.1, q = 0, C = 1, G = 5, M = 5, T = 1, Y=1.5
        let parameters = CGMYParameters {
            sigma: 0.0,
            c: 1.0,
            g: 5.0,
            m: 5.0,
            y: 1.5,
            speed: 0.0,
            v0: 1.0,
            eta_v: 0.0,
            rho: 0.0,
        };
        let strikes = vec![100.0];
        let num_u: usize = 256;
        let t = 1.0;
        let rate = 0.1;
        let asset = 100.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            false,
            &CFParameters::CGMY(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        assert_abs_diff_eq!(results[0].value, 49.790905469, epsilon = 0.00001);
    }
    #[test]
    fn test_cgmy_price_3() {
        //https://mpra.ub.uni-muenchen.de/8914/4/MPRA_paper_8914.pdf pg 18
        //S0 = 100, K = 100, r = 0.1, q = 0, C = 1, G = 5, M = 5, T = 1, Y=1.98
        let parameters = CGMYParameters {
            sigma: 0.0,
            c: 1.0,
            g: 5.0,
            m: 5.0,
            y: 1.98,
            speed: 0.0,
            v0: 1.0,
            eta_v: 0.0,
            rho: 0.0,
        };
        let strikes = vec![100.0];
        let num_u: usize = 256;
        let t = 1.0;
        let rate = 0.1;
        let asset = 100.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            false,
            &CFParameters::CGMY(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        assert_abs_diff_eq!(results[0].value, 99.999905510, epsilon = 0.00001);
    }
    #[test]
    fn test_merton_price() {
        //https://www.upo.es/personal/jfernav/papers/Jumps_JOD_.pdf pg 8
        let sig_l = 0.05_f64.sqrt();
        let mu_l = -sig_l.powi(2) * 0.5;
        let parameters = MertonParameters {
            sigma: sig_l,
            lambda: 1.0,
            mu_l,
            sig_l,
            speed: 0.0,
            v0: 1.0,
            eta_v: 0.0,
            rho: 0.0,
        };
        let strikes = vec![35.0];
        let num_u: usize = 256;
        let t = 0.5;
        let rate = 0.1;
        let asset = 38.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            false,
            &CFParameters::Merton(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        assert_abs_diff_eq!(results[0].value, 5.9713, epsilon = 0.0001);
    }
    #[test]
    fn test_merton_price_subset_heston() {
        //https://mpra.ub.uni-muenchen.de/8914/4/MPRA_paper_8914.pdf pg 15
        let sig_l = 0.0;
        let mu_l = 0.0;
        let b: f64 = 0.0398;
        let a = 1.5768;
        let c = 0.5751;
        let rho = -0.5711;
        let v0 = 0.0175;
        let parameters = MertonParameters {
            sigma: b.sqrt(),
            lambda: 0.0,
            mu_l,
            sig_l,
            speed: a,
            v0: v0 / b,
            eta_v: c / b.sqrt(),
            rho,
        };
        let strikes = vec![100.0];
        let num_u: usize = 256;
        let t = 1.0;
        let rate = 0.0;
        let asset = 100.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            false,
            &CFParameters::Merton(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        assert_abs_diff_eq!(results[0].value, 5.78515545, epsilon = 0.0001);
    }
    #[test]
    fn test_heston() {
        //https://mpra.ub.uni-muenchen.de/8914/4/MPRA_paper_8914.pdf pg 15
        let b: f64 = 0.0398;
        let a = 1.5768;
        let c = 0.5751;
        let rho = -0.5711;
        let v0 = 0.0175;
        let parameters = HestonParameters {
            sigma: b.sqrt(),
            speed: a,
            v0,
            eta_v: c,
            rho,
        };
        let strikes = vec![100.0];
        let num_u: usize = 256;
        let t = 1.0;
        let rate = 0.0;
        let asset = 100.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            false,
            &CFParameters::Heston(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        assert_abs_diff_eq!(results[0].value, 5.78515545, epsilon = 0.0001);
    }
    #[test]
    fn test_monte_carlo() {
        // ../../techdoc/OptionCalculation.Rnw
        let parameters = MertonParameters {
            sigma: 0.2,
            lambda: 0.5,
            mu_l: -0.05,
            sig_l: 0.1,
            speed: 0.3,
            v0: 0.9,
            eta_v: 0.2,
            rho: -0.5,
        };
        let strikes = vec![50.0];
        let num_u: usize = 256;
        let t = 1.0;
        let rate = 0.03;
        let asset = 50.0;
        let results = get_option_results_as_json(
            CALL_PRICE,
            false,
            &CFParameters::Merton(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        //MC price is 4.793274
        assert!(results[0].value > 4.781525);
        assert!(results[0].value < 4.805023);
    }
    #[test]
    fn test_risk_measures() {
        //https://github.com/phillyfan1138/levy-functions/issues/27
        let parameters = MertonParameters {
            sigma: 0.3183,
            lambda: 0.204516,
            mu_l: -0.302967,
            sig_l: 0.220094,
            speed: 2.6726,
            v0: 0.237187,
            eta_v: 0.0,
            rho: -0.182754,
        };
        let num_u: usize = 256;
        let t = 0.187689;
        let rate = 0.004;
        let quantile = 0.01;
        let results = get_risk_measure_results_as_json(
            &CFParameters::Merton(parameters),
            5.0,
            num_u,
            t,
            rate,
            quantile,
        )
        .unwrap();
        assert_abs_diff_eq!(results.value_at_risk, 0.261503, epsilon = 0.00001);
    }
    fn mean_of_cf(cf: &impl Fn(&Complex<f64>) -> Complex<f64>, h: f64) -> f64 {
        //the characteristic functions in this stack are moment generating functions: cf(u)=E[e^{ux}]
        let plus = cf(&Complex::new(h, 0.0));
        let minus = cf(&Complex::new(-h, 0.0));
        ((plus - minus) / Complex::new(2.0 * h, 0.0)).re
    }
    fn cgmy_diffusion_clock() -> CFParameters {
        //diffusion + CGMY jumps + CIR stochastic clock with leverage effect
        CFParameters::CGMY(CGMYParameters {
            sigma: 0.2,
            c: 0.3,
            g: 5.0,
            m: 5.0,
            y: 1.5,
            speed: 0.3,
            v0: 1.0,
            eta_v: 0.1,
            rho: -0.3,
        })
    }
    #[test]
    fn test_cgmy_diffusion_time_change_is_martingale() {
        //E[S_T] = S_0 e^{rt} must hold when the asset has both a diffusion and
        //CGMY jumps under the CIR time change (techdoc, model 3)
        let parameters = cgmy_diffusion_clock();
        let t = 1.2;
        let rate = 0.1;
        let mean = mean_of_log_return(&parameters, 4.0, 256, t, rate);
        assert_abs_diff_eq!(mean, (rate * t).exp(), epsilon = 0.0001);
    }
    #[test]
    fn test_cgmy_diffusion_time_change_clock_has_unit_mean() {
        //the techdoc requires the long run expectation of the clock's instantaneous
        //rate v_t to be one, so with v0=1 the expected time change E[tau_t]=t
        let (c, g, m, y) = (0.3, 5.0, 5.0, 1.5);
        let (sigma, v0, speed, eta_v, rho) = (0.2, 1.0, 0.3, 0.1, -0.3);
        let (t, rate) = (1.2, 0.0);
        let cf = cf_functions::cgmy::cgmy_time_change_cf(
            t, rate, c, g, m, y, sigma, v0, speed, eta_v, rho,
        );
        //x_T = r t + tau_T (sigma_2 mu_cgmy - psi_l(sigma_2) - sigma_1^2/2), with sigma_2=1
        let psi_sigma = cf_functions::cgmy::cgmy_log_cf(&Complex::new(1.0, 0.0), c, g, m, y);
        let slope =
            cf_functions::cgmy::cgmy_expectation(c, g, m, y) - psi_sigma.re - sigma * sigma * 0.5;
        let expected_clock = (mean_of_cf(&cf, 0.0001) - rate * t) / slope;
        assert_abs_diff_eq!(expected_clock, t, epsilon = 0.000001);
    }
    #[test]
    fn test_cgmy_diffusion_time_change_put_call_parity() {
        let strikes = vec![30.0, 40.0, 50.0, 60.0, 80.0];
        let (t, rate, asset) = (0.9, 0.03, 50.0);
        let calls = get_option_results_as_json(
            CALL_PRICE,
            false,
            &cgmy_diffusion_clock(),
            10.0,
            256,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        let puts = get_option_results_as_json(
            PUT_PRICE,
            false,
            &cgmy_diffusion_clock(),
            10.0,
            256,
            asset,
            t,
            rate,
            &strikes,
        )
        .unwrap();
        for (strike, call, put) in strikes
            .iter()
            .zip(calls.iter())
            .zip(puts.iter())
            .map(|((s, c), p)| (s, c, p))
        {
            assert_abs_diff_eq!(
                call.value - put.value,
                asset - strike * (-rate * t).exp(),
                epsilon = 0.0001
            );
        }
    }
    fn cgmyse_clock(y: f64, eta_v: f64) -> CGMYSEParameters {
        //self exciting CGMY: the shared (negative, g side) jumps move the log price down and
        //the clock up.  y must stay below one so that the shared jumps are a subordinator.
        CGMYSEParameters {
            sigma: 0.9,
            c: 0.3,
            g: 5.0,
            m: 5.0,
            y,
            speed: 0.3,
            v0: 1.0,
            eta_v,
        }
    }
    #[test]
    fn test_cgmyse_is_martingale() {
        let parameters = cgmyse_clock(0.9, 0.1);
        let (t, rate) = (1.2, 0.1);
        //six spread units rather than four: the truncation is of the e^x weighted tail, and the
        //truncation range is now measured in real standard deviations instead of the inflated
        //ones that adding sigma^2 to the jump variance used to give
        let mean = mean_of_log_return(&CFParameters::CGMYSE(parameters), 6.0, 256, t, rate);
        assert_abs_diff_eq!(mean, (rate * t).exp(), epsilon = 0.0001);
    }
    #[test]
    fn test_cgmyse_clock_has_unit_mean() {
        //As with the CIR clock, the long run expectation of the clock must be one, so E[tau_t]=t
        //whether or not the clock responds to the asset's jumps.  This is the invariant that
        //cf_functions applied the jump size twice and therefore missed.
        let (c, g, m, y, sigma) = (0.3, 5.0, 5.0, 0.9, 0.9);
        let (t, rate) = (1.2, 0.0);
        let psi_sigma = cf_functions::cgmy::cgmy_log_cf(&Complex::new(sigma, 0.0), c, g, m, y);
        let slope = sigma * cf_functions::cgmy::cgmy_expectation(c, g, m, y) - psi_sigma.re;
        for eta_v in [0.0, 0.1, 0.3] {
            let cf = cf_functions::cgmy::cgmyse_time_change_cf(
                t, rate, c, g, m, y, sigma, 1.0, 0.3, eta_v, 4096,
            );
            let expected_clock = (mean_of_cf(&cf, 0.0001) - rate * t) / slope;
            assert_abs_diff_eq!(expected_clock, t, epsilon = 0.0001);
        }
    }
    #[test]
    fn test_cgmyse_leverage_steepens_the_smile() {
        //negative leverage: the clock jumps up when the asset jumps down, so downside gets
        //fatter and upside thinner than the same model without the jump driven clock
        let (asset, t, rate) = (50.0, 1.0, 0.05);
        let prices = |eta_v: f64, indicator: i32, strikes: &[f64]| {
            get_option_results_as_json(
                indicator,
                false,
                &CFParameters::CGMYSE(cgmyse_clock(0.9, eta_v)),
                10.0,
                256,
                asset,
                t,
                rate,
                strikes,
            )
            .unwrap()
        };
        let otm_puts = [30.0, 35.0];
        let otm_calls = [65.0, 70.0];
        for index in 0..otm_puts.len() {
            assert!(
                prices(0.3, PUT_PRICE, &otm_puts)[index].value
                    > prices(0.0, PUT_PRICE, &otm_puts)[index].value
            );
            assert!(
                prices(0.3, CALL_PRICE, &otm_calls)[index].value
                    < prices(0.0, CALL_PRICE, &otm_calls)[index].value
            );
        }
    }
    #[test]
    fn test_cgmyse_truncation_vol_is_the_spread_of_the_log_price() {
        //sigma multiplies the CGMY process in this model, it is not a diffusion volatility, so
        //the truncation range has to scale the jump term by sigma instead of adding sigma^2 to
        //it the way cgmy_diffusion_vol does for the plain CGMY model
        let (c, g, m, y, sigma, v0, speed, eta_v) = (0.5, 10.0, 10.0, 0.5, 0.35, 0.98, 0.5, 0.2);
        let (t, rate) = (1.0, 0.04);
        let vol = cgmyse_log_price_vol(c, g, m, y, sigma, v0, speed, t);
        let diffusion_vol = cf_functions::cgmy::cgmy_diffusion_vol(sigma, c, g, m, y, t);
        //the variance of the log return, read off the characteristic function itself
        let cf = cf_functions::cgmy::cgmyse_time_change_cf(
            t, rate, c, g, m, y, sigma, v0, speed, eta_v, 4096,
        );
        let h = 1e-4;
        let log_cf = |u: f64| cf(&Complex::new(u, 0.0)).ln().re;
        let variance = (log_cf(h) - 2.0 * log_cf(0.0) + log_cf(-h)) / (h * h);
        assert_abs_diff_eq!(variance.sqrt(), vol, epsilon = 0.0001);
        //the old expression was over six times too wide for these parameters
        assert!(diffusion_vol > 5.0 * vol);
    }
    #[test]
    fn test_expected_clock() {
        //E[v_s] = 1 + (v0 - 1)e^{-speed s} so E[tau_t] = t + (v0 - 1)(1 - e^{-speed t})/speed,
        //and without mean reversion the clock just runs at v0
        assert_abs_diff_eq!(expected_clock(1.0, 0.5, 1.0), 1.0, epsilon = 1e-12);
        assert_abs_diff_eq!(expected_clock(0.5, 0.0, 2.0), 1.0, epsilon = 1e-12);
        assert_abs_diff_eq!(
            expected_clock(0.9, 0.5, 1.0),
            1.0 - 0.1 * (1.0 - (-0.5f64).exp()) / 0.5,
            epsilon = 1e-12
        );
        //continuous at speed = 0
        assert_abs_diff_eq!(
            expected_clock(0.7, 1e-9, 1.5),
            expected_clock(0.7, 0.0, 1.5),
            epsilon = 1e-6
        );
    }
    #[test]
    fn test_inversion_domain_covers_the_requested_strikes() {
        //a strike outside the symmetric log domain of the inversion is extrapolated and comes
        //back outside its no arbitrage bounds, so the domain follows the strikes when they reach
        //further out than the model does
        let asset = 50.0;
        let strikes = vec![25.0, 75.0];
        let max_strike = get_domain_max_strike(asset, 10.0, 0.058, &strikes);
        assert!(max_strike > 2.0 * 75.0);
        assert!(asset * asset / max_strike < 13.0);
        //an ordinary smile, where the model range dominates, is left alone
        assert_abs_diff_eq!(
            get_domain_max_strike(asset, 10.0, 0.3, &strikes),
            get_max_strike(asset, 10.0, 0.3),
            epsilon = 1e-9
        );
        //the domain never collapses, which would make the u grid spacing infinite
        assert!(get_domain_max_strike(asset, 10.0, 0.0, &[asset]) > asset);
    }
    #[test]
    fn test_cgmyse_far_out_of_money_strikes_have_an_implied_volatility() {
        //the strikes below reach about thirteen standard deviations of a model whose log price
        //only moves six percent a year, so the prices sit on their no arbitrage bounds and used
        //to come back a hair outside them, which black scholes cannot invert
        let parameters = CFParameters::CGMYSE(CGMYSEParameters {
            c: 0.5,
            g: 10.0,
            m: 10.0,
            y: 0.5,
            sigma: 0.35,
            v0: 0.98,
            speed: 0.5,
            eta_v: 0.2,
        });
        let strikes = vec![
            25.0,
            30.555555555555557,
            36.111111111111114,
            41.666666666666664,
            47.22222222222222,
            52.77777777777778,
            58.33333333333333,
            63.888888888888886,
            69.44444444444444,
            75.0,
        ];
        for indicator in [CALL_PRICE, PUT_PRICE].iter() {
            let results = get_option_results_as_json(
                *indicator,
                true,
                &parameters,
                10.0,
                256,
                50.0,
                1.0,
                0.04,
                &strikes,
            )
            .unwrap();
            assert_eq!(results.len(), strikes.len());
            for element in results.iter() {
                assert!(element.value.is_finite());
                let implied_volatility = element.iv.expect("implied volatility should exist");
                assert!(implied_volatility > 0.0 && implied_volatility.is_finite());
            }
        }
    }
    #[test]
    fn test_cgmy_y_one_and_zero_are_the_limits() {
        //Gamma(-y) has poles at y=0 and y=1; the y=1 pole cancels in the full cf while the
        //y=0 limit is a difference of two gamma variables.  Both must agree with their neighbors
        let strikes = vec![100.0];
        let price = |y: f64| {
            get_option_results_as_json(
                CALL_PRICE,
                false,
                &CFParameters::CGMY(CGMYParameters {
                    sigma: 0.2,
                    c: 1.0,
                    g: 5.0,
                    m: 4.0,
                    y,
                    speed: 0.0,
                    v0: 1.0,
                    eta_v: 0.0,
                    rho: 0.0,
                }),
                10.0,
                256,
                100.0,
                1.0,
                0.1,
                &strikes,
            )
            .unwrap()[0]
                .value
        };
        //tolerances well below materiality: a cf that degenerated to one (as the y=1 branch did
        //before cf_functions 0.17) would return the black scholes price of the diffusion alone
        println!("y=0 limit gap {}", (price(0.0) - price(1e-6)).abs());
        println!("y=1 limit gap {}", (price(1.0) - price(1.0 + 1e-6)).abs());
        println!(
            "y=1 price {} vs y=0.9999 price {}",
            price(1.0),
            price(0.9999)
        );
        assert_abs_diff_eq!(price(0.0), price(1e-6), epsilon = 0.0001);
        assert_abs_diff_eq!(price(1.0), price(1.0 + 1e-6), epsilon = 0.0001);
        assert_abs_diff_eq!(price(1.0), price(0.9999), epsilon = 0.01);
    }
    #[test]
    fn test_deterministic_clock_scales_business_time() {
        //with neither mean reversion nor a diffusion in the clock, v_t is the constant v0 and the
        //model must reduce to the untimed model run for v0*t of business time.  Before
        //cf_functions 0.17 the constant clock ignored v0 entirely.
        let price = |v0: f64, maturity: f64| {
            get_option_results_as_json(
                CALL_PRICE,
                false,
                &CFParameters::CGMY(CGMYParameters {
                    sigma: 0.0,
                    c: 1.0,
                    g: 5.0,
                    m: 5.0,
                    y: 1.5,
                    speed: 0.0,
                    v0,
                    eta_v: 0.0,
                    rho: 0.0,
                }),
                10.0,
                256,
                100.0,
                maturity,
                0.0,
                &[100.0],
            )
            .unwrap()[0]
                .value
        };
        //half the business time at double the clock is the same model
        assert_abs_diff_eq!(price(0.5, 2.0), price(1.0, 1.0), epsilon = 0.000001);
        assert_abs_diff_eq!(price(1.5, 1.0 / 1.5), price(1.0, 1.0), epsilon = 0.000001);
        //and a constant clock really does change the price
        assert!(price(0.5, 1.0) < price(1.0, 1.0));
    }
    #[test]
    fn test_cgmyse_y_at_or_above_one_is_rejected() {
        //at y=1 the one sided exponent has a pole (NaN) and above one the shared jumps are not a
        //subordinator, so the time change is not an increasing process
        let strikes = vec![50.0];
        for y in [1.0, 1.2] {
            let result = get_option_results_as_json(
                CALL_PRICE,
                false,
                &CFParameters::CGMYSE(cgmyse_clock(y, 0.1)),
                10.0,
                256,
                50.0,
                1.0,
                0.05,
                &strikes,
            );
            assert!(result.is_err());
        }
    }
    fn mean_of_log_return(
        parameters: &CFParameters,
        density_scale: f64,
        num_u: usize,
        t: f64,
        rate: f64,
    ) -> f64 {
        let values =
            get_density_results_as_json(parameters, density_scale, num_u, t, rate).unwrap();
        let num_x = values.len() as f64;
        let x_max = values[values.len() - 1].at_point;
        let dx = 2.0 * x_max / (num_x - 1.0);
        values
            .iter()
            .map(
                |GraphElement {
                     at_point, value, ..
                 }| value * at_point.exp() * dx,
            )
            .sum()
    }
    #[test]
    fn test_cgmy_y_close_to_two_is_an_error_not_nan() {
        //y must be strictly below two: the variance (and therefore the truncation
        //range of the inversion) explodes as y approaches two
        let strikes = vec![100.0];
        for y in [1.9999, 2.0] {
            let parameters = CFParameters::CGMY(CGMYParameters {
                sigma: 0.0,
                c: 1.0,
                g: 5.0,
                m: 5.0,
                y,
                speed: 0.0,
                v0: 1.0,
                eta_v: 0.0,
                rho: 0.0,
            });
            let results = get_option_results_as_json(
                CALL_PRICE,
                false,
                &parameters,
                10.0,
                256,
                100.0,
                1.0,
                0.1,
                &strikes,
            );
            assert!(results.is_err());
            assert_eq!(
                results.unwrap_err().to_string(),
                "Numerical inversion failed: the characteristic function could not be inverted for the given parameters"
            );
        }
    }
    #[test]
    fn test_error_for_out_of_bounds_constant() {
        let sig_l = 0.05_f64.sqrt();
        let mu_l = -sig_l.powi(2) * 0.5;
        let parameters = MertonParameters {
            sigma: sig_l,
            lambda: 1.0,
            mu_l,
            sig_l,
            speed: 0.0,
            v0: 1.0,
            eta_v: 0.0,
            rho: 0.0,
        };
        let strikes = vec![35.0];
        let num_u: usize = 256;
        let t = 0.5;
        let rate = 0.1;
        let asset = 38.0;
        let integer_that_is_not_an_option = -1;
        let results = get_option_results_as_json(
            integer_that_is_not_an_option,
            false,
            &CFParameters::Merton(parameters),
            10.0,
            num_u,
            asset,
            t,
            rate,
            &strikes,
        );
        assert!(results.is_err());
        assert_eq!(
            results.unwrap_err().to_string(),
            "Function indicator -1 does not exist."
        );
    }
}
