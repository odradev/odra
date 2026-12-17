//! This example demonstrates how to use the `odra-cli` tool to deploy and interact with a smart contract.

use flapper::flapper::Flapper;
use flipper::flipper::Flipper;
use odra::host::{HostEnv, NoArgs};
use odra_cli::{
    deploy::DeployScript,
    scenario::{Args, Error, Scenario, ScenarioMetadata},
    CommandArg, ContractProvider, DeployedContractsContainer, DeployerExt,
    OdraCli,
};

/// Deploys the `Flipper` and `Flapper` contracts.
pub struct ContractsDeployScript;

impl DeployScript for ContractsDeployScript {
    fn deploy(
        &self,
        env: &HostEnv,
        container: &mut DeployedContractsContainer,
    ) -> Result<(), odra_cli::deploy::Error> {
        let _ = Flipper::load_or_deploy(
            &env,
            NoArgs,
            container,
            // An install costs about 212 CSPR (see the `gas_costs` tests): 270 CSPR leaves a margin.
            270_000_000_000,
        )?;

        let _ = Flapper::load_or_deploy(
            &env,
            NoArgs,
            container,
            // An install costs about 212 CSPR (see the `gas_costs` tests): 270 CSPR leaves a margin.
            270_000_000_000,
        )?;

        Ok(())
    }
}

/// Scenario that flips the state of both `Flipper` and `Flapper` contracts.
pub struct FlipThemAll;

impl Scenario for FlipThemAll {
    fn args(&self) -> Vec<CommandArg> {
        vec![]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        _args: Args,
    ) -> Result<(), Error> {
        let mut flipper = container.contract_ref::<Flipper>(env)?;
        let mut flapper = container.contract_ref::<Flapper>(env)?;

        // A flip or a flap costs about 0.14 CSPR (see the `gas_costs` tests), but with a gas limit
        // below 2.5 CSPR, the minimum payment of a transaction (`baseline_motes_amount` in the
        // chainspec of mainnet, testnet and NCTL), a node rejects the transaction.
        env.set_gas(2_500_000_000);
        flipper.try_flip()?;
        flapper.try_flap()?;

        Ok(())
    }
}

impl ScenarioMetadata for FlipThemAll {
    const NAME: &'static str = "flip_them_all";
    const DESCRIPTION: &'static str = "Flips the state of the Flipper and Flapper contracts.";
}

/// Main function to run the CLI tool.
pub fn main() {
    OdraCli::new()
        .about("CLI tool for {{project-name}} smart contract")
        .deploy(ContractsDeployScript)
        .contract::<Flipper>()
        .contract::<Flapper>()
        .scenario(FlipThemAll)
        .build()
        .run();
}
