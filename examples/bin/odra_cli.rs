//! The Odra CLI of the examples: deploys the contracts and runs the livenet scenarios.
//!
//! Every scenario that used to be a separate `*_on_livenet` binary lives here:
//!
//! ```bash
//! cargo run --bin odra_cli --features livenet -- deploy
//! cargo run --bin odra_cli -- contract DogContract name
//! cargo run --bin odra_cli -- scenario erc20-transfer --amount 1000
//! cargo run --bin odra_cli -- child ChildCounterFactory alice value
//! cargo run --bin odra_cli -- --help
//! ```
use core::time::Duration;
use odra::casper_types::bytesrepr::Bytes;
use odra::casper_types::{U256, U512};
use odra::host::{Deployer, HostEnv, HostRef, HostRefLoader, InstallConfig, NoArgs};
use odra::prelude::*;
use odra::schema::casper_contract_schema::NamedCLType;
use odra::schema::NamedCLTyped;
use odra_cli::{
    cspr,
    deploy::DeployScript,
    scenario::{Args, Error, Scenario, ScenarioMetadata},
    CommandArg, ContractProvider, DeployedContractsContainer, DeployerExt, OdraCli
};
use odra_examples::contracts::gasless_cep18::authorization::{
    sign_transfer_authorization, TransferWithAuthorization
};
use odra_examples::contracts::gasless_cep18::{GaslessCep18, GaslessCep18InitArgs};
use odra_examples::contracts::tlw::{TimeLockWallet, TimeLockWalletInitArgs};
use odra_examples::factory::children::{
    ChildCounter, ChildCounterFactory, ChildCounterFactoryInitArgs
};
use odra_examples::factory::counter::{
    BetterCounterFactory, BetterCounterUpgradeArgs, Counter, CounterFactory
};
use odra_examples::features::events::{NativePartyStarted, PartyContract};
use odra_examples::features::module_nesting::NestedOdraTypesContract;
use odra_examples::features::offchain::BalanceBook;
use odra_examples::features::storage::variable::{DogContract, DogContractInitArgs};
use odra_modules::cep18_token::{Cep18, Cep18InitArgs};
use odra_modules::erc20::{Erc20, Erc20HostRef, Erc20InitArgs};
use std::time::Instant;

/// Deploys every contract the scenarios need, reusing the ones already in the container.
pub struct DeployScriptForExamples;

impl DeployScript for DeployScriptForExamples {
    fn deploy(
        &self,
        env: &HostEnv,
        container: &mut DeployedContractsContainer
    ) -> Result<(), odra_cli::deploy::Error> {
        _ = DogContract::load_or_deploy_with_cfg(
            env,
            None,
            DogContractInitArgs {
                barks: true,
                weight: 10,
                name: "Mantus".to_string()
            },
            InstallConfig::upgradable::<DogContract>(),
            container,
            cspr!(450)
        )?;
        Erc20::load_or_deploy(env, erc20_args(), container, cspr!(450))?;
        Cep18::load_or_deploy(
            env,
            Cep18InitArgs {
                name: "Plascoin".to_string(),
                symbol: "PLS".to_string(),
                decimals: 2,
                initial_supply: U256::from(10_000)
            },
            container,
            // 287.6 CSPR measured on nctl.
            cspr!(400)
        )?;
        // `all_balances` and `balances_of` of the book are `#[odra(offchain)]`: the CLI lists them
        // next to the entry points and runs them on the host.
        BalanceBook::load_or_deploy(env, NoArgs, container, cspr!(300))?;
        // A one-second lock, so the `tlw` scenario can withdraw right after depositing.
        TimeLockWallet::load_or_deploy(
            env,
            TimeLockWalletInitArgs {
                lock_duration: Duration::from_secs(1).as_millis() as u64
            },
            container,
            cspr!(300)
        )?;
        NestedOdraTypesContract::load_or_deploy(env, NoArgs, container, cspr!(300))?;
        // A factory with its own logic: `contract ChildCounterFactory create_counter` makes a
        // counter, `child ChildCounterFactory <name> <entry point>` calls it.
        ChildCounterFactory::load_or_deploy_with_cfg(
            env,
            None,
            ChildCounterFactoryInitArgs { max_start: 100 },
            InstallConfig::upgradable::<ChildCounterFactory>(),
            container,
            cspr!(600)
        )?;
        Ok(())
    }
}

fn erc20_args() -> Erc20InitArgs {
    Erc20InitArgs {
        name: "Plascoin".to_string(),
        symbol: "PLS".to_string(),
        decimals: 10,
        initial_supply: Some(U256::from(10_000))
    }
}

/// `--recipient` if given, otherwise the second configured account.
fn recipient_or_second_account(env: &HostEnv, args: &Args) -> Address {
    args.get_single::<Address>("recipient")
        .unwrap_or_else(|_| env.get_account(1))
}

fn recipient_arg() -> CommandArg {
    CommandArg::new(
        "recipient",
        "Recipient of the tokens; defaults to the second configured account",
        Address::ty()
    )
}

/// Checks if the name of the deployed dog matches the provided name.
pub struct DogCheckScenario;

impl Scenario for DogCheckScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![CommandArg::new("name", "The name of the dog", NamedCLType::String).required()]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        args: Args
    ) -> Result<(), Error> {
        let dog_contract = container.contract_ref::<DogContract>(env)?;
        let test_name = args.get_single::<String>("name")?;

        let actual_name = dog_contract.try_name()?;
        if test_name != actual_name {
            odra_cli::log(format!("Dog name mismatch: expected {actual_name}"));
            return Err(Error::OdraError {
                message: "Error".to_string()
            });
        }

        Ok(())
    }
}

impl ScenarioMetadata for DogCheckScenario {
    const NAME: &'static str = "check";
    const DESCRIPTION: &'static str =
        "Checks if the name of the deployed dog matches the provided name";
}

/// Upgrades the deployed `DogContract` to the current wasm.
pub struct DogUpgradeScenario;

impl Scenario for DogUpgradeScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        _args: Args
    ) -> Result<(), Error> {
        let dog_contract = container.contract_ref::<DogContract>(env)?;
        env.set_gas(cspr!(450));
        let upgraded = DogContract::try_upgrade(env, dog_contract.address(), NoArgs);
        env.set_gas(0);
        let upgraded = upgraded?;
        odra_cli::log(format!(
            "Upgraded DogContract, name after upgrade: {}",
            upgraded.try_name()?
        ));
        Ok(())
    }
}

impl ScenarioMetadata for DogUpgradeScenario {
    const NAME: &'static str = "upgrade";
    const DESCRIPTION: &'static str = "Upgrades the deployed DogContract to the current wasm";
}

/// Transfers ERC20 tokens and prints both balances (formerly `erc20_on_livenet`).
pub struct Erc20TransferScenario;

impl Scenario for Erc20TransferScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![
            recipient_arg(),
            CommandArg::new("amount", "Amount of tokens", NamedCLType::U256).required(),
        ]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        args: Args
    ) -> Result<(), Error> {
        let mut token = container.contract_ref::<Erc20>(env)?;
        let owner = env.caller();
        let recipient = recipient_or_second_account(env, &args);
        let amount = args.get_single::<U256>("amount")?;

        odra_cli::log(format!("Token name: {}", token.try_name()?));
        env.set_gas(cspr!(3));
        token.try_transfer(&recipient, &amount)?;
        odra_cli::log(format!(
            "Owner's balance: {}",
            token.try_balance_of(&owner)?
        ));
        odra_cli::log(format!(
            "Recipient's balance: {}",
            token.try_balance_of(&recipient)?
        ));
        Ok(())
    }
}

impl ScenarioMetadata for Erc20TransferScenario {
    const NAME: &'static str = "erc20-transfer";
    const DESCRIPTION: &'static str =
        "Transfers ERC20 tokens to an account and prints the balances";
    // One `transfer` transaction (the balances are read without one), so it also runs from a
    // multisig account whose other signers sign that one transaction.
    const SINGLE_TX: bool = true;
}

/// Transfers and approves CEP-18 tokens (formerly `cep18_on_livenet`).
pub struct Cep18TransferScenario;

impl Scenario for Cep18TransferScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![
            recipient_arg(),
            CommandArg::new("amount", "Amount of tokens", NamedCLType::U256).required(),
        ]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        args: Args
    ) -> Result<(), Error> {
        let mut token = container.contract_ref::<Cep18>(env)?;
        let owner = env.caller();
        let recipient = recipient_or_second_account(env, &args);
        let amount = args.get_single::<U256>("amount")?;

        odra_cli::log(format!("Token name: {}", token.try_name()?));
        env.set_gas(cspr!(3));
        token.try_transfer(&recipient, &amount)?;
        token.try_approve(&recipient, &(amount * 5))?;
        odra_cli::log(format!(
            "Owner's balance: {}",
            token.try_balance_of(&owner)?
        ));
        odra_cli::log(format!(
            "Recipient's balance: {}",
            token.try_balance_of(&recipient)?
        ));
        odra_cli::log(format!(
            "Recipient's allowance: {}",
            token.try_allowance(&owner, &recipient)?
        ));
        Ok(())
    }
}

impl ScenarioMetadata for Cep18TransferScenario {
    const NAME: &'static str = "cep18-transfer";
    const DESCRIPTION: &'static str =
        "Transfers CEP-18 tokens to an account, approves five times as much and prints the balances";
}

/// Deposits CSPR into the time lock wallet and withdraws most of it (formerly `tlw_on_livenet`).
pub struct TimeLockWalletScenario;

impl Scenario for TimeLockWalletScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![]
    }

    fn run(
        &self,
        env: &HostEnv,
        container: &DeployedContractsContainer,
        _args: Args
    ) -> Result<(), Error> {
        let mut wallet = container.contract_ref::<TimeLockWallet>(env)?;
        let caller = env.caller();

        // A payable call goes through the proxy caller, and the first one an account ever makes
        // also creates the purse the proxy keeps for it: 6.53 CSPR measured on nctl, 3.69 CSPR
        // for the calls after it.
        env.set_gas(cspr!(10));
        wallet.with_tokens(U512::from(cspr!(100))).try_deposit()?;
        odra_cli::log(format!(
            "Balance after deposit: {}",
            wallet.try_get_balance(&caller)?
        ));
        // 2.84 CSPR measured.
        env.set_gas(cspr!(4));
        wallet.try_withdraw(&U512::from(cspr!(99)))?;
        odra_cli::log(format!(
            "Balance after withdrawal: {}",
            wallet.try_get_balance(&caller)?
        ));
        Ok(())
    }
}

impl ScenarioMetadata for TimeLockWalletScenario {
    const NAME: &'static str = "tlw";
    const DESCRIPTION: &'static str = "Deposits 100 CSPR into the TimeLockWallet and withdraws 99";
}

/// Shows what `InstallConfig::allow_key_override` does (formerly `odra_cfg_on_livenet`): the same
/// package key can be installed twice only when overriding is allowed.
pub struct InstallConfigScenario;

impl Scenario for InstallConfigScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![]
    }

    fn run(
        &self,
        env: &HostEnv,
        _container: &DeployedContractsContainer,
        _args: Args
    ) -> Result<(), Error> {
        let cfg = |allow_key_override| InstallConfig {
            package_named_key: "OverrideDemo".to_string(),
            is_upgradable: false,
            allow_key_override
        };

        env.set_gas(cspr!(450));
        let first = Erc20::try_deploy_with_cfg(env, erc20_args(), cfg(false))?;
        odra_cli::log(format!("First install: {}", first.address().to_string()));

        env.set_gas(cspr!(450));
        let second = Erc20::try_deploy_with_cfg(env, erc20_args(), cfg(true))?;
        odra_cli::log(format!(
            "Second install with allow_key_override = true: {}",
            second.address().to_string()
        ));

        env.set_gas(cspr!(450));
        let third = Erc20::try_deploy_with_cfg(env, erc20_args(), cfg(false));
        odra_cli::log(format!(
            "Third install with allow_key_override = false: {:?}",
            third.map(|t| t.address().to_string())
        ));
        Ok(())
    }
}

impl ScenarioMetadata for InstallConfigScenario {
    const NAME: &'static str = "install-config";
    const DESCRIPTION: &'static str =
        "Installs the same package key three times to show allow_key_override";
}

/// Deploys a factory, spawns child contracts, upgrades the factory and the children (formerly
/// `factory_example`).
pub struct FactoryScenario;

impl Scenario for FactoryScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![]
    }

    fn run(
        &self,
        env: &HostEnv,
        _container: &DeployedContractsContainer,
        _args: Args
    ) -> Result<(), Error> {
        env.set_gas(cspr!(480));
        let mut factory = CounterFactory::try_deploy_with_cfg(
            env,
            NoArgs,
            InstallConfig {
                package_named_key: "TestFactory".to_string(),
                is_upgradable: true,
                allow_key_override: true
            }
        )?;

        env.set_gas(cspr!(270));
        let (from_ten, _) = factory.try_new_contract(String::from("FromTen"), 10)?;
        let (from_two, _) = factory.try_new_contract(String::from("FromTwo"), 2)?;
        odra_cli::log(format!(
            "Children: FromTen at {}, FromTwo at {}",
            from_ten.to_string(),
            from_two.to_string()
        ));

        env.set_gas(cspr!(500));
        let mut new_factory = BetterCounterFactory::try_upgrade(env, factory.address(), NoArgs)?;
        new_factory.try_upgrade_child_contract(String::from("FromTen"), 122)?;
        odra_cli::log(format!(
            "FromTen after upgrade: {}",
            Counter::load(env, from_ten).try_value()?
        ));

        env.set_gas(cspr!(900));
        let args = [("FromTwo", 42u32)]
            .into_iter()
            .map(|(name, new_value)| (name.to_string(), BetterCounterUpgradeArgs { new_value }))
            .collect::<BTreeMap<_, _>>();
        new_factory.try_batch_upgrade_child_contract(args)?;
        odra_cli::log(format!(
            "FromTwo after batch upgrade: {}",
            Counter::load(env, from_two).try_value()?
        ));
        Ok(())
    }
}

impl ScenarioMetadata for FactoryScenario {
    const NAME: &'static str = "factory";
    const DESCRIPTION: &'static str =
        "Deploys a counter factory, spawns children, upgrades the factory and the children";
}

/// Deploys several tokens at once and reads them at once with `HostEnv::concurrently`.
pub struct ConcurrentScenario;

impl Scenario for ConcurrentScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![CommandArg::new(
            "count",
            "How many tokens to deploy; defaults to 3",
            NamedCLType::U32
        )]
    }

    fn run(
        &self,
        env: &HostEnv,
        _container: &DeployedContractsContainer,
        args: Args
    ) -> Result<(), Error> {
        let count = args.get_single::<u32>("count").unwrap_or(3);
        env.set_gas(cspr!(450));

        let started = Instant::now();
        let addresses = env.concurrently((0..count).collect(), |env, i| {
            let mut args = erc20_args();
            args.name = format!("Plascoin {i}");
            args.symbol = format!("PLS{i}");
            args.initial_supply = Some(U256::from(1_000 * (i + 1)));
            Erc20::deploy(env, args).address()
        });
        odra_cli::log(format!(
            "Deployed {count} tokens concurrently in {:.1?}",
            started.elapsed()
        ));

        // The same reads, one after another in this environment and spread over worker threads.
        let read = |token: &Erc20HostRef| -> Result<(String, String, U256), Error> {
            Ok((
                token.try_name()?,
                token.try_symbol()?,
                token.try_total_supply()?
            ))
        };
        let started = Instant::now();
        let sequential = addresses
            .iter()
            .map(|address| read(&Erc20::load(env, *address)))
            .collect::<Result<Vec<_>, _>>()?;
        let sequential_time = started.elapsed();

        let started = Instant::now();
        let concurrent =
            env.concurrently(addresses, |env, address| read(&Erc20::load(env, address)));
        let concurrent = concurrent.into_iter().collect::<Result<Vec<_>, _>>()?;
        let concurrent_time = started.elapsed();

        if sequential != concurrent {
            return Err(Error::OdraError {
                message: format!(
                    "concurrent reads differ from sequential ones: {concurrent:?} vs {sequential:?}"
                )
            });
        }
        for (name, symbol, supply) in &concurrent {
            odra_cli::log(format!("{name} ({symbol}): total supply {supply}"));
        }
        odra_cli::log(format!(
            "Read {count} tokens: {sequential_time:.1?} one after another, {concurrent_time:.1?} concurrently"
        ));
        Ok(())
    }
}

impl ScenarioMetadata for ConcurrentScenario {
    const NAME: &'static str = "concurrent";
    const DESCRIPTION: &'static str =
        "Deploys several tokens at once and reads them at once with HostEnv::concurrently";
}

/// Native events on livenet: the ones emitted by this session's transactions are readable.
pub struct NativeEventsScenario;

impl Scenario for NativeEventsScenario {
    fn run(
        &self,
        env: &HostEnv,
        _container: &DeployedContractsContainer,
        _args: Args
    ) -> Result<(), Error> {
        // Scenarios run with per-call event capture off; this one is about events.
        env.set_captures_events(true);
        env.set_gas(cspr!(300));
        // `init` emits one CES event and one native event.
        let mut party = PartyContract::deploy(env, NoArgs);
        let caller = env.caller();
        let native_after_init = env.native_events_count(&party);
        let first: NativePartyStarted = env.get_native_event(&party, 0).map_err(event_error)?;

        env.set_gas(cspr!(3));
        party.try_emit()?;
        let native_after_emit = env.native_events_count(&party);
        let last_call = party.last_call();
        let emitted_now = last_call.native_event_names();

        odra_cli::log(format!(
            "Native events: {native_after_init} after init, {native_after_emit} after emit; \
             the last call emitted {emitted_now:?}; first event caller {:?}, block time {}",
            first.caller, first.block_time
        ));
        if native_after_init != 1 || native_after_emit != 2 || first.caller != caller {
            return Err(Error::OdraError {
                message: "native events of the session's transactions are not all visible"
                    .to_string()
            });
        }
        if emitted_now != vec!["NativePartyStarted".to_string()] {
            return Err(Error::OdraError {
                message: format!("last_call() should list the native event, got {emitted_now:?}")
            });
        }
        // CES events are read from the contract's storage and stay in step.
        if env.events_count(&party) != 2 {
            return Err(Error::OdraError {
                message: "two CES events were expected".to_string()
            });
        }
        Ok(())
    }
}

impl ScenarioMetadata for NativeEventsScenario {
    const NAME: &'static str = "native-events";
    const DESCRIPTION: &'static str =
        "Deploys the party contract and reads the native events its transactions emitted";
}

fn event_error(e: odra::EventError) -> Error {
    Error::OdraError {
        message: format!("{e:?}")
    }
}

/// Main function to run the CLI tool.
pub fn main() {
    let cli = OdraCli::new()
        .about("Odra examples cli tool")
        .deploy(DeployScriptForExamples)
        .contract::<DogContract>()
        .contract::<Erc20>()
        .contract::<Cep18>()
        .contract::<TimeLockWallet>()
        .contract::<BalanceBook>()
        .contract::<NestedOdraTypesContract>()
        .contract::<ChildCounterFactory>()
        .factory_children::<ChildCounterFactory, ChildCounter>()
        .scenario(DogCheckScenario)
        .scenario(DogUpgradeScenario)
        .scenario(Erc20TransferScenario)
        .scenario(Cep18TransferScenario)
        .scenario(TimeLockWalletScenario)
        .scenario(InstallConfigScenario)
        .scenario(FactoryScenario)
        .scenario(GaslessTransferScenario)
        .scenario(ConcurrentScenario)
        .scenario(NativeEventsScenario);
    cli.build().run();
}

/// A gasless CEP-18 transfer authorized with an EIP-712 signature (formerly `gassless_example`):
/// Alice signs a transfer, Charlie submits it and pays the gas.
pub struct GaslessTransferScenario;

impl Scenario for GaslessTransferScenario {
    fn args(&self) -> Vec<CommandArg> {
        vec![]
    }

    fn run(
        &self,
        env: &HostEnv,
        _container: &DeployedContractsContainer,
        _args: Args
    ) -> Result<(), Error> {
        let chain_name = std::env::var("ODRA_CASPER_LIVENET_CHAIN_NAME")
            .unwrap_or_else(|_| "casper-test".to_string());
        env.set_gas(cspr!(500));
        let mut contract = GaslessCep18::try_deploy(
            env,
            GaslessCep18InitArgs {
                chain_name: chain_name.clone()
            }
        )?;
        let (alice, bob, charlie) = (env.get_account(0), env.get_account(1), env.get_account(2));
        let auth = TransferWithAuthorization {
            from: alice,
            to: bob,
            value: U256::from(1000),
            valid_after: 0,
            valid_before: u64::MAX,
            nonce: [0u8; 32]
        };
        let signature = sign_transfer_authorization(env, &chain_name, &contract.address(), &auth);
        odra_cli::log(format!(
            "Signature: 0x{}",
            signature
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ));

        env.set_caller(charlie);
        contract.try_transfer_with_authorization(
            alice,
            bob,
            auth.value,
            auth.valid_after,
            auth.valid_before,
            Bytes::from(auth.nonce.to_vec()),
            env.public_key(&alice),
            signature
        )?;
        odra_cli::log(format!(
            "Transfer with authorization succeeded; Bob's balance: {}",
            contract.try_balance_of(&bob)?
        ));
        Ok(())
    }
}

impl ScenarioMetadata for GaslessTransferScenario {
    const NAME: &'static str = "gasless";
    const DESCRIPTION: &'static str =
        "Submits a CEP-18 transfer signed by another account (EIP-712 authorization)";
}
