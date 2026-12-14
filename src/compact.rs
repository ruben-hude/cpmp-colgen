//! Résout par HiGHS la relaxation linéaire de la formulation compacte du
//! problème de localisation et renvoie sa valeur objectif.

use crate::instance::Instance;
use good_lp::solvers::highs::highs;
use good_lp::{constraint, variables, Expression, Solution, SolverModel, Variable};

/// Résout la relaxation linéaire de la formulation compacte classique.
pub fn solve_compact_lp(instance: &Instance) -> Result<f64, String> {
    instance.validate()?;

    let n_clients = instance.num_clients;
    let n_sites = instance.num_sites;
    let mut vars = variables!();

    let y_vars: Vec<Variable> = (0..n_sites)
        .map(|_| vars.add(good_lp::variable().min(0.0).max(1.0)))
        .collect();
    let x_vars: Vec<Vec<Variable>> = (0..n_clients)
        .map(|_| {
            (0..n_sites)
                .map(|_| vars.add(good_lp::variable().min(0.0).max(1.0)))
                .collect()
        })
        .collect();

    let mut objective: Expression = (0..n_sites)
        .map(|j| instance.fixed_costs[j] * y_vars[j])
        .sum();
    for i in 0..n_clients {
        for j in 0..n_sites {
            objective += instance.assignment_cost(i, j) * x_vars[i][j];
        }
    }

    let mut model = vars.minimise(objective).using(highs);

    for i in 0..n_clients {
        let expr: Expression = (0..n_sites).map(|j| x_vars[i][j]).sum();
        model.add_constraint(constraint!(expr == 1.0));
    }

    let p_expr: Expression = y_vars.iter().copied().sum();
    model.add_constraint(constraint!(p_expr == instance.p as f64));

    for i in 0..n_clients {
        for j in 0..n_sites {
            model.add_constraint(constraint!(x_vars[i][j] <= y_vars[j]));
        }
    }

    for j in 0..n_sites {
        let cap_expr: Expression = (0..n_clients)
            .map(|i| instance.demands[i] * x_vars[i][j])
            .sum();
        model.add_constraint(constraint!(cap_expr <= instance.capacities[j] * y_vars[j]));
    }

    let solution = model
        .solve()
        .map_err(|e| format!("Échec résolution formulation compacte LP: {e:?}"))?;

    let mut objective_value = 0.0;
    for j in 0..n_sites {
        objective_value += instance.fixed_costs[j] * solution.value(y_vars[j]);
    }
    for i in 0..n_clients {
        for j in 0..n_sites {
            objective_value += instance.assignment_cost(i, j) * solution.value(x_vars[i][j]);
        }
    }
    Ok(objective_value)
}
