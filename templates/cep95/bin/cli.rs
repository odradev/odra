//! This example demonstrates how to use the `odra-cli` tool to deploy and interact with a smart contract.

use {{project-name}}::token::{MyToken, MyTokenInitArgs};
use odra::schema::casper_contract_schema::NamedCLType;
use odra::{casper_types::U256, host::HostEnv};
use odra_cli::{
    deploy::DeployScript,
    scenario::{Args, Error, Scenario, ScenarioMetadata},
    CommandArg, ContractProvider, DeployedContractsContainer, DeployerExt,
    OdraCli,
};

/// Deploys the `MyToken` and adds it to the container.
pub struct MyTokenDeployScript;

impl DeployScript for MyTokenDeployScript {
    fn deploy(
        &self,
        env: &HostEnv,
        container: &mut DeployedContractsContainer,
    ) -> Result<(), odra_cli::deploy::Error> {
        let _contract = MyToken::load_or_deploy(
            &env,
            MyTokenInitArgs {
                name: "MYToken".to_string(),
                symbol: "MT".to_string(),
            },
            container,
            // The install costs about 334 CSPR (see the `gas_costs` test): 400 CSPR leaves a margin.
            400_000_000_000,
        )?;

        Ok(())
    }
}

/// Scenario that mints a token to the caller and burns it.
pub struct MintAndBurn;

impl Scenario for MintAndBurn {
    fn args(&self) -> Vec<CommandArg> {
        vec![
            CommandArg::new("token_id", "Token id", NamedCLType::U256).required(),
        ]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        args: Args,
    ) -> Result<(), Error> {
        let mut contract = container.contract_ref::<MyToken>(env)?;
        // Only the owner of the contract mints, and only the owner of a token burns it:
        // the caller is both.
        let to = env.caller();
        let token_id = args.get_single::<U256>("token_id")?;

        // A mint costs about 0.98 CSPR and a burn 0.59 CSPR (see the `gas_costs` test), but with a gas
        // limit below 2.5 CSPR, the minimum payment of a transaction (`baseline_motes_amount` in the
        // chainspec of mainnet, testnet and NCTL), a node rejects the transaction.
        env.set_gas(2_500_000_000);
        contract.mint(to, token_id, vec![]);
        contract.burn(token_id);

        assert_eq!(
            contract.balance_of(to),
            U256::zero(),
            "Balance of the caller should be zero after minting and burning"
        );

        Ok(())
    }
}

impl ScenarioMetadata for MintAndBurn {
    const NAME: &'static str = "mint_and_burn";
    const DESCRIPTION: &'static str =
        "This scenario mints a token to the caller and then burns it.";
}

/// Main function to run the CLI tool.
pub fn main() {
    OdraCli::new()
        .about("CLI tool for {{project-name}} smart contract")
        .deploy(MyTokenDeployScript)
        .contract::<MyToken>()
        .scenario(MintAndBurn)
        .build()
        .run();
}
