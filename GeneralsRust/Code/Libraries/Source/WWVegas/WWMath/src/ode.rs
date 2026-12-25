//! Ordinary Differential Equation (ODE) solver system.
//!
//! This module provides various numerical integration methods for solving systems
//! of ordinary differential equations. It includes implementations of:
//! - Euler's method (first-order)
//! - Midpoint method (second-order Runge-Kutta)
//! - Classic fourth-order Runge-Kutta method
//! - Fifth-order Runge-Kutta method
//!
//! The system is designed around traits that allow different ODE systems
//! to be integrated using the same numerical methods.

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_approx_eq(a: f32, b: f32, tolerance: f32) {
        assert!(
            (a - b).abs() < tolerance,
            "Expected {} ≈ {}, difference: {}",
            a,
            b,
            (a - b).abs()
        );
    }

}
