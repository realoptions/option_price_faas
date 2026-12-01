use fang_oost_option::option_calibration::OptionDataMaturity;
use rocket::response::Responder;
use rocket::serde::json::{json, Error as JsonError, Value};
use rocket::tokio::task::JoinError;
use serde_derive::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;
pub enum ErrorType {
    OutOfBounds(String),
    NoExist(String),
    FunctionError(String),
    NoConvergence(),
    NumericalError(String),
    ValueAtRiskError(String),
    JsonError(String),
    OptimizationError(String),
}

#[derive(Debug, PartialEq, Responder, Serialize)]
#[response(status = 400, content_type = "json")]
pub struct ParameterError {
    msg: Value,
}

impl ParameterError {
    pub fn new(error_type: &ErrorType) -> Self {
        ParameterError {
            msg: json!({"err":match error_type {
                ErrorType::OutOfBounds(parameter) => {
                    format!("Parameter {} out of bounds.", parameter)
                }
                ErrorType::NoExist(parameter) => format!("Parameter {} does not exist.", parameter),
                ErrorType::FunctionError(parameter) => {
                    format!("Function indicator {} does not exist.", parameter)
                }
                ErrorType::NoConvergence() => format!("Root does not exist for implied volatility"),
                ErrorType::NumericalError(message) => {
                    format!("Numerical inversion failed: {}", message)
                }
                ErrorType::ValueAtRiskError(message) => format!("{}", message),
                ErrorType::JsonError(message) => format!("{}", message),
                ErrorType::OptimizationError(message)=>format!("{}", message)
            }}),
        }
    }
}

impl From<cf_dist_utils::ValueAtRiskError> for ParameterError {
    fn from(error: cf_dist_utils::ValueAtRiskError) -> ParameterError {
        ParameterError::new(&ErrorType::ValueAtRiskError(error.to_string()))
    }
}

impl From<JoinError> for ParameterError {
    fn from(error: JoinError) -> ParameterError {
        ParameterError::new(&ErrorType::JsonError(error.to_string()))
    }
}

impl From<JsonError<'_>> for ParameterError {
    fn from(error: JsonError) -> ParameterError {
        let msg = match error {
            JsonError::Io(err) => err.to_string(),
            JsonError::Parse(v, err) => format!("parse error {}, received {}", err, v),
        };
        ParameterError::new(&ErrorType::JsonError(msg))
    }
}

impl fmt::Display for ParameterError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.msg.get("err").unwrap().as_str().unwrap())
    }
}
impl Error for ParameterError {
    fn description(&self) -> &str {
        self.msg.get("err").unwrap().as_str().unwrap()
    }
}

#[derive(Serialize, Deserialize)]
pub struct ConstraintsSchema<'a> {
    pub lower: f64,
    pub upper: f64,
    pub types: &'a str,
    pub description: &'a str,
}
#[derive(Serialize, Deserialize)]
pub struct CGMYParameters {
    pub c: f64,
    pub g: f64,
    pub m: f64,
    pub y: f64,
    pub sigma: f64,
    pub v0: f64,
    pub speed: f64,
    pub eta_v: f64,
    pub rho: f64,
}
#[derive(Serialize, Deserialize)]
pub struct CGMYSEParameters {
    pub c: f64,
    pub g: f64,
    pub m: f64,
    pub y: f64,
    pub sigma: f64,
    pub v0: f64,
    pub speed: f64,
    pub eta_v: f64,
}
#[derive(Serialize, Deserialize)]
pub struct MertonParameters {
    pub lambda: f64,
    pub mu_l: f64,
    pub sig_l: f64,
    pub sigma: f64,
    pub v0: f64,
    pub speed: f64,
    pub eta_v: f64,
    pub rho: f64,
}
#[derive(Serialize, Deserialize)]
pub struct HestonParameters {
    pub sigma: f64,
    pub v0: f64,
    pub speed: f64,
    pub eta_v: f64,
    pub rho: f64,
}

#[derive(Serialize)]
pub struct CalibrationResponse {
    pub parameters: CFParameters,
    pub final_cost_value: f64,
}
#[derive(Deserialize)]
pub struct CalibrationParameters {
    pub option_data: Vec<OptionDataMaturity>,
    pub asset: f64,
    pub num_u: usize,
    pub rate: f64,
}

impl CGMYParameters {
    fn to_vector(&self) -> Vec<(f64, &str)> {
        vec![
            (self.c, "c"),
            (self.g, "g"),
            (self.m, "m"),
            (self.y, "y"),
            (self.sigma, "sigma"),
            (self.v0, "v0"),
            (self.speed, "speed"),
            (self.eta_v, "eta_v"),
            (self.rho, "rho"),
        ]
    }
}
impl CGMYSEParameters {
    fn to_vector(&self) -> Vec<(f64, &str)> {
        vec![
            (self.c, "c"),
            (self.g, "g"),
            (self.m, "m"),
            (self.y, "y"),
            (self.sigma, "sigma"),
            (self.v0, "v0"),
            (self.speed, "speed"),
            (self.eta_v, "eta_v"),
        ]
    }
}
impl HestonParameters {
    fn to_vector(&self) -> Vec<(f64, &str)> {
        vec![
            (self.sigma, "sigma"),
            (self.v0, "v0"),
            (self.speed, "speed"),
            (self.eta_v, "eta_v"),
            (self.rho, "rho"),
        ]
    }
}
impl MertonParameters {
    fn to_vector(&self) -> Vec<(f64, &str)> {
        vec![
            (self.lambda, "lambda"),
            (self.mu_l, "mu_l"),
            (self.sig_l, "sig_l"),
            (self.sigma, "sigma"),
            (self.v0, "v0"),
            (self.speed, "speed"),
            (self.eta_v, "eta_v"),
            (self.rho, "rho"),
        ]
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum CFParameters {
    Merton(MertonParameters),
    CGMY(CGMYParameters),
    CGMYSE(CGMYSEParameters),
    Heston(HestonParameters),
}

#[derive(Serialize, Deserialize)]
pub struct OptionParameters {
    pub maturity: f64,
    pub rate: f64,
    pub asset: Option<f64>,
    pub strikes: Option<Vec<f64>>,
    pub quantile: Option<f64>,
    pub num_u: usize, //raised to the power of two.  if this is 8, then there will be 2^8=256 discrete "u"
    pub cf_parameters: CFParameters,
}

#[derive(Serialize)]
pub struct ParameterConstraints<'a> {
    pub rate: &'a ConstraintsSchema<'a>,
    pub asset: &'a ConstraintsSchema<'a>,
    pub maturity: &'a ConstraintsSchema<'a>,
    pub num_u: &'a ConstraintsSchema<'a>,
    pub quantile: &'a ConstraintsSchema<'a>,
}

#[derive(Serialize)]
pub struct MertonConstraints<'a> {
    pub lambda: &'a ConstraintsSchema<'a>,
    pub mu_l: &'a ConstraintsSchema<'a>,
    pub sig_l: &'a ConstraintsSchema<'a>,
    pub sigma: &'a ConstraintsSchema<'a>,
    pub v0: &'a ConstraintsSchema<'a>,
    pub speed: &'a ConstraintsSchema<'a>,
    pub eta_v: &'a ConstraintsSchema<'a>,
    pub rho: &'a ConstraintsSchema<'a>,
}

#[derive(Serialize)]
pub struct CGMYConstraints<'a> {
    pub c: &'a ConstraintsSchema<'a>,
    pub g: &'a ConstraintsSchema<'a>,
    pub m: &'a ConstraintsSchema<'a>,
    pub y: &'a ConstraintsSchema<'a>,
    pub sigma: &'a ConstraintsSchema<'a>,
    pub v0: &'a ConstraintsSchema<'a>,
    pub speed: &'a ConstraintsSchema<'a>,
    pub eta_v: &'a ConstraintsSchema<'a>,
    pub rho: &'a ConstraintsSchema<'a>,
}

#[derive(Serialize)]
pub struct CGMYSEConstraints<'a> {
    pub c: &'a ConstraintsSchema<'a>,
    pub g: &'a ConstraintsSchema<'a>,
    pub m: &'a ConstraintsSchema<'a>,
    pub y: &'a ConstraintsSchema<'a>,
    pub sigma: &'a ConstraintsSchema<'a>,
    pub v0: &'a ConstraintsSchema<'a>,
    pub speed: &'a ConstraintsSchema<'a>,
    pub eta_v: &'a ConstraintsSchema<'a>,
}

#[derive(Serialize)]
pub struct HestonConstraints<'a> {
    pub sigma: &'a ConstraintsSchema<'a>,
    pub v0: &'a ConstraintsSchema<'a>,
    pub speed: &'a ConstraintsSchema<'a>,
    pub eta_v: &'a ConstraintsSchema<'a>,
    pub rho: &'a ConstraintsSchema<'a>,
}

impl CGMYConstraints<'_> {
    pub fn to_vector(&self) -> Vec<&ConstraintsSchema> {
        vec![
            &self.c,
            &self.g,
            &self.m,
            &self.y,
            &self.sigma,
            &self.v0,
            &self.speed,
            &self.eta_v,
            &self.rho,
        ]
    }
}
impl CGMYSEConstraints<'_> {
    pub fn to_vector(&self) -> Vec<&ConstraintsSchema> {
        vec![
            &self.c,
            &self.g,
            &self.m,
            &self.y,
            &self.sigma,
            &self.v0,
            &self.speed,
            &self.eta_v,
        ]
    }
}
impl HestonConstraints<'_> {
    pub fn to_vector(&self) -> Vec<&ConstraintsSchema> {
        vec![&self.sigma, &self.v0, &self.speed, &self.eta_v, &self.rho]
    }
}
impl MertonConstraints<'_> {
    pub fn to_vector(&self) -> Vec<&ConstraintsSchema> {
        vec![
            &self.lambda,
            &self.mu_l,
            &self.sig_l,
            &self.sigma,
            &self.v0,
            &self.speed,
            &self.eta_v,
            &self.rho,
        ]
    }
}

pub const PARAMETER_CONSTRAINTS: ParameterConstraints = ParameterConstraints {
    rate: &ConstraintsSchema {
        lower: 0.0,
        upper: 0.4,
        types: "float",
        description: "Annualized risk-free interest rate",
    },
    asset: &ConstraintsSchema {
        lower: 0.0,
        upper: 1000000.0,
        types: "float",
        description: "Underlying asset",
    },
    maturity: &ConstraintsSchema {
        lower: 0.0,
        upper: 1000000.0,
        types: "float",
        description: "Time in years till option expiration",
    },
    num_u: &ConstraintsSchema {
        lower: 5.0,
        upper: 10.0,
        types: "int",
        description: "Exponent for the precision of the numeric inversion.  For example, 8 represents 2^8=256."
    },
    quantile: &ConstraintsSchema {
        lower: 0.0,
        upper: 1.0,
        types: "float",
        description: "Quantile of (risk-neutral) distribution of the underlying asset.  For example, 0.05 would map to a 95% VaR."
    },
};

pub const MERTON_CONSTRAINTS: MertonConstraints = MertonConstraints {
    lambda: &ConstraintsSchema {
        lower: 0.0,
        upper: 2.0,
        types: "float",
        description: "Annualized frequency of jumps for the asset process",
    },
    mu_l: &ConstraintsSchema {
        lower: -1.0,
        upper: 1.0,
        types: "float",
        description: "Mean jump size",
    },
    sig_l: &ConstraintsSchema {
        lower: 0.0,
        upper: 2.0,
        types: "float",
        description: "Volatility of jump size",
    },
    sigma: &ConstraintsSchema {
        lower: 0.0,
        upper: 1.0,
        types: "float",
        description: "Volatility of diffusion component of asset process",
    },
    v0: &ConstraintsSchema {
        lower: 0.2,
        upper: 1.8,
        types: "float",
        description: "Initial value of the time-change diffusion",
    },
    speed: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Rate at which time-change diffusion reverts to mean",
    },
    eta_v: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Volatility of time-change diffusion",
    },
    rho: &ConstraintsSchema {
        lower: -1.0,
        upper: 1.0,
        types: "float",
        description: "Correlation between asset and time-change diffusions",
    },
};

pub const CGMY_CONSTRAINTS: CGMYConstraints = CGMYConstraints {
    c: &ConstraintsSchema {
        lower: 0.0,
        upper: 2.0,
        types: "float",
        description: "Parameter C from CGMY, controls overall level of jump frequency",
    },
    g: &ConstraintsSchema {
        lower: 0.0,
        upper: 20.0,
        types: "float",
        description:
            "Parameter G from CGMY, controls rate of decay for left side of asset distribution",
    },
    m: &ConstraintsSchema {
        lower: 0.0,
        upper: 20.0,
        types: "float",
        description:
            "Parameter M from CGMY, controls rate of decay for right side of asset distribution",
    },
    y: &ConstraintsSchema {
        lower: -1.0,
        upper: 2.0,
        types: "float",
        description: "Parameter Y from CGMY, characterizes fine structure of jumps.  Must be strictly less than two: as Y approaches two the variance of the process explodes and prices can no longer be computed.",
    },
    sigma: &ConstraintsSchema {
        lower: 0.0,
        upper: 1.0,
        types: "float",
        description: "Volatility of diffusion component of asset process",
    },
    v0: &ConstraintsSchema {
        lower: 0.2,
        upper: 1.8,
        types: "float",
        description: "Initial value of the time-change diffusion",
    },
    speed: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Rate at which time-change diffusion reverts to mean",
    },
    eta_v: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Volatility of time-change diffusion",
    },
    rho: &ConstraintsSchema {
        lower: -1.0,
        upper: 1.0,
        types: "float",
        description: "Correlation between asset and time-change diffusions",
    },
};

pub const CGMYSE_CONSTRAINTS: CGMYSEConstraints = CGMYSEConstraints {
    c: &ConstraintsSchema {
        lower: 0.0,
        upper: 2.0,
        types: "float",
        description: "Parameter C from CGMY, controls overall level of jump frequency",
    },
    g: &ConstraintsSchema {
        lower: 0.0,
        upper: 20.0,
        types: "float",
        description:
            "Parameter G from CGMY, controls rate of decay for left side of asset distribution",
    },
    m: &ConstraintsSchema {
        lower: 0.0,
        upper: 20.0,
        types: "float",
        description:
            "Parameter M from CGMY, controls rate of decay for right side of asset distribution",
    },
    y: &ConstraintsSchema {
        lower: -1.0,
        upper: 1.0,
        types: "float",
        description: "Parameter Y from CGMY, characterizes fine structure of jumps.  Must be strictly less than one for the self-exciting model: the negative jumps that drive the time-change have to form a subordinator (an increasing clock).",
    },
    sigma: &ConstraintsSchema {
        lower: 0.0,
        upper: 1.0,
        types: "float",
        description: "Scale of the CGMY process for the asset",
    },
    v0: &ConstraintsSchema {
        lower: 0.2,
        upper: 1.8,
        types: "float",
        description: "Initial value of the time-change.  The long run mean of the time-change is one",
    },
    speed: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Rate at which the time-change reverts to mean",
    },
    eta_v: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Size of each negative CGMY jump's contribution to the time-change (delta).  The self-exciting time-change has no diffusion component, so this is not a volatility.",
    },
};

pub const HESTON_CONSTRAINTS: HestonConstraints = HestonConstraints {
    sigma: &ConstraintsSchema {
        lower: 0.0,
        upper: 1.0,
        types: "float",
        description: "Square root of mean of variance process",
    },
    v0: &ConstraintsSchema {
        lower: 0.001,
        upper: 1.5,
        types: "float",
        description: "Square root of initial value of the instantaneous variance",
    },
    speed: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Rate at which variance reverts to mean",
    },
    eta_v: &ConstraintsSchema {
        lower: 0.0,
        upper: 3.0,
        types: "float",
        description: "Vol of vol: volatility of instantaneous variance",
    },
    rho: &ConstraintsSchema {
        lower: -1.0,
        upper: 1.0,
        types: "float",
        description: "Correlation between asset and variance diffusions",
    },
};

fn check_constraint<'a>(
    parameter: f64,
    constraint: &'a ConstraintsSchema,
    parameter_name: &'a str,
) -> Result<(), ParameterError> {
    if parameter >= constraint.lower && parameter <= constraint.upper {
        Ok(())
    } else {
        Err(ParameterError::new(&ErrorType::OutOfBounds(
            parameter_name.to_string(),
        )))
    }
}
fn check_constraint_option<'a>(
    parameter: &Option<f64>,
    constraint: &'a ConstraintsSchema,
    parameter_name: &'a str,
) -> Result<(), ParameterError> {
    match parameter {
        Some(param) => check_constraint(*param, constraint, parameter_name),
        None => Ok(()),
    }
}

pub fn check_parameters<'a>(
    parameters: &OptionParameters,
    constraints: &ParameterConstraints,
) -> Result<(), ParameterError> {
    check_constraint_option(&parameters.asset, &constraints.asset, "asset")?;
    check_constraint(parameters.maturity, &constraints.maturity, "maturity")?;
    check_constraint(parameters.rate, &constraints.rate, "rate")?;
    check_constraint(parameters.num_u as f64, &constraints.num_u, "num_u")?;
    check_constraint_option(&parameters.quantile, &constraints.quantile, "quantile")?;
    Ok(())
}
pub fn check_heston_parameters<'a>(
    parameters: &HestonParameters,
    constraints: &HestonConstraints,
) -> Result<(), ParameterError> {
    for ((param, name), constraint) in parameters.to_vector().iter().zip(constraints.to_vector()) {
        check_constraint(*param, &constraint, name)?;
    }
    Ok(())
}
pub fn check_merton_parameters<'a>(
    parameters: &MertonParameters,
    constraints: &MertonConstraints,
) -> Result<(), ParameterError> {
    for ((param, name), constraint) in parameters.to_vector().iter().zip(constraints.to_vector()) {
        check_constraint(*param, &constraint, name)?;
    }
    Ok(())
}
pub fn check_cgmy_parameters<'a>(
    parameters: &CGMYParameters,
    constraints: &CGMYConstraints,
) -> Result<(), ParameterError> {
    for ((param, name), constraint) in parameters.to_vector().iter().zip(constraints.to_vector()) {
        check_constraint(*param, &constraint, name)?;
    }
    Ok(())
}
pub fn check_cgmyse_parameters<'a>(
    parameters: &CGMYSEParameters,
    constraints: &CGMYSEConstraints,
) -> Result<(), ParameterError> {
    //the clock is driven by the negative jumps of the CGMY process, which only form an increasing
    //subordinator for y strictly below one.  At y=1 the one sided exponent has a pole.
    if parameters.y >= 1.0 {
        return Err(ParameterError::new(&ErrorType::OutOfBounds(
            "y".to_string(),
        )));
    }
    for ((param, name), constraint) in parameters.to_vector().iter().zip(constraints.to_vector()) {
        check_constraint(*param, &constraint, name)?;
    }
    Ok(())
}

pub fn throw_no_exist_error(parameter: &str) -> ParameterError {
    ParameterError::new(&ErrorType::NoExist(parameter.to_string()))
}
pub fn throw_no_convergence_error() -> ParameterError {
    ParameterError::new(&ErrorType::NoConvergence())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_throw_no_exist_error() {
        let err = throw_no_exist_error("hello");
        assert_eq!(err.to_string(), "Parameter hello does not exist.");
    }
    #[test]
    fn test_check_convergence_error() {
        let err = throw_no_convergence_error();
        assert_eq!(
            err.to_string(),
            "Root does not exist for implied volatility"
        );
    }
    #[test]
    fn test_check_constraint_option() {
        let constraint = ConstraintsSchema {
            lower: 0.0,
            upper: 1.0,
            types: "float",
            description: "hello",
        };
        let parameter = Some(0.5);
        let result = check_constraint_option(&parameter, &constraint, "hello");
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_constraint_option_failure() {
        let constraint = ConstraintsSchema {
            lower: 0.0,
            upper: 1.0,
            types: "float",
            description: "hello",
        };
        let parameter = None;
        let result = check_constraint_option(&parameter, &constraint, "hello");
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_constraint_option_failure_bounds() {
        let constraint = ConstraintsSchema {
            lower: 0.0,
            upper: 1.0,
            types: "float",
            description: "hello",
        };
        let parameter = Some(5.0);
        let result = check_constraint_option(&parameter, &constraint, "hello");
        assert!(result.is_err());
        assert_eq!(
            result.unwrap_err().to_string(),
            "Parameter hello out of bounds.".to_string()
        );
    }
    #[test]
    fn test_check_parameters_ok() {
        let parameters = OptionParameters {
            rate: 0.05,
            asset: Some(50.0),
            strikes: None,
            quantile: None,
            num_u: 8,
            maturity: 1.0,
            cf_parameters: CFParameters::Heston(HestonParameters {
                sigma: 0.3,
                v0: 0.2,
                speed: 0.5,
                eta_v: 0.3,
                rho: -0.2,
            }),
        };
        let result = check_parameters(&parameters, &PARAMETER_CONSTRAINTS);
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_parameters_err() {
        let parameters = OptionParameters {
            rate: -0.05,
            asset: Some(50.0),
            strikes: None,
            quantile: None,
            maturity: 1.0,
            num_u: 8,
            cf_parameters: CFParameters::Heston(HestonParameters {
                sigma: 0.3,
                v0: 0.2,
                speed: 0.5,
                eta_v: 0.3,
                rho: -0.2,
            }),
        };
        let result = check_parameters(&parameters, &PARAMETER_CONSTRAINTS);
        assert!(result.is_err());
        assert_eq!(
            result.unwrap_err().to_string(),
            "Parameter rate out of bounds."
        );
    }
    #[test]
    fn test_check_heston_parameters_ok() {
        let parameters = HestonParameters {
            sigma: 0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
            rho: -0.2,
        };
        let result = check_heston_parameters(&parameters, &HESTON_CONSTRAINTS);
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_heston_parameters_err() {
        let parameters = HestonParameters {
            sigma: -0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
            rho: -0.2,
        };
        let result = check_heston_parameters(&parameters, &HESTON_CONSTRAINTS);
        assert!(result.is_err());
        assert_eq!(
            result.unwrap_err().to_string(),
            "Parameter sigma out of bounds."
        );
    }
    #[test]
    fn test_check_merton_parameters_ok() {
        let parameters = MertonParameters {
            lambda: 0.5,
            mu_l: -0.05,
            sig_l: 0.2,
            sigma: 0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
            rho: -0.2,
        };
        let result = check_merton_parameters(&parameters, &MERTON_CONSTRAINTS);
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_merton_parameters_err() {
        let parameters = MertonParameters {
            lambda: 0.5,
            mu_l: -0.05,
            sig_l: 0.2,
            sigma: -0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
            rho: -0.2,
        };
        let result = check_merton_parameters(&parameters, &MERTON_CONSTRAINTS);
        assert!(result.is_err());
        assert_eq!(
            result.unwrap_err().to_string(),
            "Parameter sigma out of bounds."
        );
    }
    #[test]
    fn test_check_cgmy_parameters_ok() {
        let parameters = CGMYParameters {
            c: 0.5,
            g: 3.0,
            m: 3.0,
            y: 0.2,
            sigma: 0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
            rho: -0.2,
        };
        let result = check_cgmy_parameters(&parameters, &CGMY_CONSTRAINTS);
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_cgmy_parameters_err() {
        let parameters = CGMYParameters {
            c: 0.5,
            g: 3.0,
            m: 3.0,
            y: 0.2,
            sigma: -0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
            rho: -0.2,
        };
        let result = check_cgmy_parameters(&parameters, &CGMY_CONSTRAINTS);
        assert!(result.is_err());
        assert_eq!(
            result.unwrap_err().to_string(),
            "Parameter sigma out of bounds."
        );
    }
    #[test]
    fn test_check_cgmyse_parameters_ok() {
        let parameters = CGMYSEParameters {
            c: 0.5,
            g: 3.0,
            m: 3.0,
            y: 0.2,
            sigma: 0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
        };
        let result = check_cgmyse_parameters(&parameters, &CGMYSE_CONSTRAINTS);
        assert!(result.is_ok());
    }
    #[test]
    fn test_check_cgmyse_parameters_err() {
        let parameters = CGMYSEParameters {
            c: 0.5,
            g: 3.0,
            m: 3.0,
            y: 0.2,
            sigma: -0.3,
            v0: 0.2,
            speed: 0.5,
            eta_v: 0.3,
        };
        let result = check_cgmyse_parameters(&parameters, &CGMYSE_CONSTRAINTS);
        assert!(result.is_err());
        assert_eq!(
            result.unwrap_err().to_string(),
            "Parameter sigma out of bounds."
        );
    }

    #[test]
    fn test_serialization_heston() {
        let json_str = r#"{
            "maturity": 0.5,
            "rate": 0.05,
            "num_u": 8,
            "cf_parameters":{
                "sigma":0.5,
                "speed":0.1,
                "v0":0.2,
                "eta_v":0.1,
                "rho":-0.5
            }
        }"#;
        let parameters: OptionParameters = serde_json::from_str(json_str).unwrap();
        match parameters.cf_parameters {
            CFParameters::Heston(cf_params) => {
                assert_eq!(cf_params.sigma, 0.5);
            }
            _ => assert!(false),
        }
    }
    #[test]
    fn test_serialization_merton() {
        let json_str = r#"{
            "maturity": 0.5,
            "rate": 0.05,
            "num_u": 8,
            "cf_parameters":{
                "sigma":0.5,
                "speed":0.1,
                "v0":0.2,
                "eta_v":0.1,
                "rho":-0.5,
                "lambda": 0.5,
                "mu_l": -0.05,
                "sig_l": 0.3
            }
        }"#;
        let parameters: OptionParameters = serde_json::from_str(json_str).unwrap();
        match parameters.cf_parameters {
            CFParameters::Merton(cf_params) => {
                assert_eq!(cf_params.sigma, 0.5);
            }
            _ => assert!(false),
        }
    }
    #[test]
    fn test_serialization_cgmy() {
        let json_str = r#"{
            "maturity": 0.5,
            "rate": 0.05,
            "num_u": 8,
            "cf_parameters":{
                "sigma":0.5,
                "speed":0.1,
                "v0":0.2,
                "eta_v":0.1,
                "rho":-0.5,
                "c": 0.5,
                "g": 3.0,
                "m": 4.0,
                "y":0.5
            }
        }"#;
        let parameters: OptionParameters = serde_json::from_str(json_str).unwrap();
        match parameters.cf_parameters {
            CFParameters::CGMY(cf_params) => {
                assert_eq!(cf_params.sigma, 0.5);
            }
            _ => assert!(false),
        }
    }
    #[test]
    fn test_serialization_cgmyse() {
        let json_str = r#"{
            "maturity": 0.5,
            "rate": 0.05,
            "num_u": 8,
            "cf_parameters":{
                "sigma":0.5,
                "speed":0.1,
                "v0":0.2,
                "eta_v":0.1,
                "c": 0.5,
                "g": 3.0,
                "m": 4.0,
                "y":0.5
            }
        }"#;
        let parameters: OptionParameters = serde_json::from_str(json_str).unwrap();
        match parameters.cf_parameters {
            CFParameters::CGMYSE(cf_params) => {
                assert_eq!(cf_params.sigma, 0.5);
            }
            _ => assert!(false),
        }
    }
}
