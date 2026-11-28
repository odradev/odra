#[cfg(test)]
mod allowance_tests {
    use core::ops::Add;

    use odra::casper_types::U256;
    use odra::host::{Deployer, HostRef, NoArgs};
    use odra::prelude::*;

    use crate::cep18::cep18_client_contract::Cep18ClientContract;
    use crate::cep18::errors::Error::{CannotTargetSelfUser, InsufficientAllowance};
    use crate::cep18::events::{DecreaseAllowance, IncreaseAllowance, SetAllowance};
    use crate::cep18_token::tests::{
        invert_address, setup, ALLOWANCE_AMOUNT_1, ALLOWANCE_AMOUNT_2, TRANSFER_AMOUNT_1
    };
    use crate::cep18_token::utils::Cep18ExampleHostRef;

    fn test_approve_for(
        cep18_token: &mut Cep18ExampleHostRef,
        sender: Address,
        owner: Address,
        spender: Address
    ) {
        let amount = TRANSFER_AMOUNT_1.into();

        // initial allowance is zero
        assert_eq!(cep18_token.allowance(&owner, &spender), 0.into());

        // when the owner approves the spender to spend tokens on their behalf
        cep18_token.env().set_caller(sender);
        cep18_token.approve(&spender, &amount);

        // then the allowance is set
        assert_eq!(cep18_token.allowance(&owner, &spender), amount);

        // then a SetAllowance event is emitted
        assert!(cep18_token.env().emitted_event(
            cep18_token,
            SetAllowance {
                owner,
                spender,
                allowance: amount
            }
        ));

        // when new allowance is set
        cep18_token.approve(&spender, &(amount.add(U256::one())));

        // then the allowance is updated
        assert_eq!(
            cep18_token.allowance(&owner, &spender),
            amount.add(U256::one())
        );

        // swapping address types
        let inverted_owner = invert_address(owner);
        let inverted_spender = invert_address(spender);
        assert_eq!(
            cep18_token.allowance(&inverted_owner, &inverted_spender),
            U256::zero()
        );
    }

    #[test]
    fn should_approve_funds() {
        // given a token
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);
        let alice = cep18_token.env().get_account(1);
        let token_address = cep18_token.address();
        let client_contract = Cep18ClientContract::deploy(cep18_token.env(), NoArgs);
        let another_client_contract = Cep18ClientContract::deploy(cep18_token.env(), NoArgs);

        let client_contract_address = client_contract.address();
        let another_client_contract_address = another_client_contract.address();

        // account to account
        test_approve_for(&mut cep18_token, owner, owner, alice);

        // account to contract
        cep18_token.approve(&client_contract_address, &ALLOWANCE_AMOUNT_1.into());
        assert_eq!(
            cep18_token.allowance(&owner, &client_contract_address),
            ALLOWANCE_AMOUNT_1.into()
        );

        client_contract.transfer_from_as_stored_contract(
            token_address,
            owner,
            client_contract_address,
            ALLOWANCE_AMOUNT_1.into()
        );
        assert_eq!(
            cep18_token.balance_of(&client_contract_address),
            ALLOWANCE_AMOUNT_1.into()
        );

        // contract to contract
        client_contract.approve_as_stored_contract(
            token_address,
            another_client_contract_address,
            ALLOWANCE_AMOUNT_1.into()
        );
        assert_eq!(
            cep18_token.allowance(&client_contract_address, &another_client_contract_address),
            ALLOWANCE_AMOUNT_1.into()
        );

        another_client_contract.transfer_from_as_stored_contract(
            token_address,
            client_contract_address,
            another_client_contract_address,
            ALLOWANCE_AMOUNT_1.into()
        );
        assert_eq!(
            cep18_token.balance_of(&another_client_contract_address),
            ALLOWANCE_AMOUNT_1.into()
        );
    }

    #[test]
    fn should_not_approve_self() {
        // given a token
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);
        let amount = ALLOWANCE_AMOUNT_1.into();

        // when the owner tries to approve themselves as a spender
        let result = cep18_token.try_approve(&owner, &amount);

        // then it fails
        assert_eq!(result.err().unwrap(), CannotTargetSelfUser.into());

        // and no allowance is recorded
        assert_eq!(cep18_token.allowance(&owner, &owner), U256::zero());
    }

    #[test]
    fn should_not_transfer_from_without_enough_allowance() {
        // given a token
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);
        let alice = cep18_token.env().get_account(1);

        // when the owner approves the spender to spend tokens on their behalf
        cep18_token.approve(&alice, &ALLOWANCE_AMOUNT_1.into());

        // then the allowance is set
        assert_eq!(
            cep18_token.allowance(&owner, &alice),
            ALLOWANCE_AMOUNT_1.into()
        );

        // and transferring more is not possible
        cep18_token.env().set_caller(alice);
        let result =
            cep18_token.try_transfer_from(&owner, &alice, &U256::from(ALLOWANCE_AMOUNT_1 + 1));
        assert_eq!(result.err().unwrap(), InsufficientAllowance.into());

        // but transferring less is possible
        cep18_token.transfer_from(&owner, &alice, &U256::from(ALLOWANCE_AMOUNT_1));
    }

    #[test]
    fn test_decrease_allowance() {
        // given a token
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);
        let alice = cep18_token.env().get_account(1);

        // when the owner approves the spender to spend tokens on their behalf
        cep18_token.approve(&alice, &ALLOWANCE_AMOUNT_1.into());

        // then the allowance is set
        assert_eq!(
            cep18_token.allowance(&owner, &alice),
            ALLOWANCE_AMOUNT_1.into()
        );

        // when the owner decreases the allowance
        cep18_token.decrease_allowance(&alice, &ALLOWANCE_AMOUNT_2.into());

        // then the allowance is decreased
        let allowance_after_decrease: U256 = (ALLOWANCE_AMOUNT_1 - ALLOWANCE_AMOUNT_2).into();
        assert_eq!(
            cep18_token.allowance(&owner, &alice),
            allowance_after_decrease
        );

        // and a DecreaseAllowance event is emitted, carrying the allowance that was
        // in effect right before the decrease was applied.
        assert!(cep18_token.env().emitted_event(
            &cep18_token,
            DecreaseAllowance {
                owner,
                spender: alice,
                allowance: ALLOWANCE_AMOUNT_1.into(),
                decr_by: ALLOWANCE_AMOUNT_2.into()
            }
        ));

        // when the allowance is increased
        cep18_token.increase_allowance(&alice, &ALLOWANCE_AMOUNT_1.into());

        // then the allowance is increased
        let allowance_after_increase: U256 = ((ALLOWANCE_AMOUNT_1 * 2) - ALLOWANCE_AMOUNT_2).into();
        assert_eq!(
            cep18_token.allowance(&owner, &alice),
            allowance_after_increase
        );

        // and an IncreaseAllowance event is emitted, carrying the allowance that was
        // in effect right before the increase was applied.
        assert!(cep18_token.env().emitted_event(
            &cep18_token,
            IncreaseAllowance {
                owner,
                spender: alice,
                allowance: allowance_after_decrease,
                inc_by: ALLOWANCE_AMOUNT_1.into()
            }
        ));
    }

    #[test]
    fn should_not_increase_allowance_for_self() {
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);

        let result = cep18_token.try_increase_allowance(&owner, &ALLOWANCE_AMOUNT_1.into());

        assert_eq!(result, Err(CannotTargetSelfUser.into()));
        assert_eq!(cep18_token.allowance(&owner, &owner), U256::zero());
    }

    #[test]
    fn should_saturate_allowance_at_max_when_increasing_above_it() {
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);
        let alice = cep18_token.env().get_account(1);
        cep18_token.approve(&alice, &U256::MAX);

        cep18_token.increase_allowance(&alice, &U256::one());

        assert_eq!(cep18_token.allowance(&owner, &alice), U256::MAX);
    }

    #[test]
    fn should_saturate_allowance_at_zero_when_decreasing_below_available() {
        // given a token with an approved spender
        let mut cep18_token = setup();
        let owner = cep18_token.env().get_account(0);
        let alice = cep18_token.env().get_account(1);
        cep18_token.approve(&alice, &ALLOWANCE_AMOUNT_2.into());

        // when the owner decreases the allowance by more than is currently available
        cep18_token.decrease_allowance(&alice, &(ALLOWANCE_AMOUNT_2 + 1).into());

        // then the call succeeds and the allowance saturates at zero, rather than
        // underflowing or reverting.
        assert_eq!(cep18_token.allowance(&owner, &alice), U256::zero());
    }
}
