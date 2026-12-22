//! The gas of installing contracts that deploy no children (Casper only).
//!
//! Guards against the code that installs a factory's children ending up in every contract's
//! stored wasm: Casper charges each stored byte, so it cost about 124 CSPR more on every install.
//! The limits are the gas measured with Odra 2.13.0 plus 5% (CounterV1 216.87, Erc20 267.98
//! CSPR on the Casper test VM; with the install code in every contract they were 343.09 and
//! 391.85).
#[cfg(test)]
mod tests {
    use crate::features::upgrade::CounterV1;
    use odra::casper_types::U512;
    use odra::host::{Deployer, HostEnv, InstallConfig, NoArgs};
    use odra::prelude::*;
    use odra::DeployReport;
    use odra_modules::erc20::{Erc20, Erc20InitArgs};

    const COUNTER_LIMIT: u64 = 227_700_000_000;
    const ERC20_LIMIT: u64 = 281_400_000_000;

    fn last_install_gas(env: &HostEnv) -> U512 {
        let report = env.gas_report();
        report
            .iter()
            .rev()
            .find_map(|report| match report {
                DeployReport::WasmDeploy { gas, .. } => Some(*gas),
                _ => None
            })
            .expect("no install in the gas report")
    }

    #[test]
    fn a_contract_without_children_installs_at_the_2_13_cost() {
        extern crate std;
        if std::env::var("ODRA_BACKEND").as_deref() != Ok("casper") {
            return;
        }
        let env = odra_test::env();
        CounterV1::deploy_with_cfg(&env, NoArgs, InstallConfig::upgradable::<CounterV1>());
        let counter = last_install_gas(&env);
        Erc20::deploy(
            &env,
            Erc20InitArgs {
                symbol: String::from("TKN"),
                name: String::from("Token"),
                decimals: 18,
                initial_supply: Some(1_000.into())
            }
        );
        let erc20 = last_install_gas(&env);
        std::eprintln!("INSTALL-GAS CounterV1={counter} Erc20={erc20}");
        assert!(
            counter <= U512::from(COUNTER_LIMIT),
            "CounterV1 install: {counter}"
        );
        assert!(erc20 <= U512::from(ERC20_LIMIT), "Erc20 install: {erc20}");
    }
}
