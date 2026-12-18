# The scenarios of MyToken. Write the ones of your contract here, one feature file per subject;
# the steps they use are in tests/steps/.
Feature: MyToken
  A CEP-18 token: holders transfer it, and let others spend part of their balance.

  Background:
    Given MyToken is deployed with 1000 tokens for Owner

  Scenario: A transfer moves tokens from the sender to the recipient
    When Owner transfers 100 tokens to Alice
    Then Alice holds 100 tokens
    And Owner holds 900 tokens

  Scenario: Nobody sends more than they hold
    When Alice tries to transfer 1 tokens to Bob
    Then it fails with InsufficientBalance
    And Bob holds 0 tokens

  Scenario: A spender moves tokens within the allowance and no further
    When Owner allows Alice to spend 50 tokens
    And Alice tries to move 30 tokens from Owner to Bob
    Then it succeeds
    And Bob holds 30 tokens
    And Alice may still spend 20 tokens of Owner
    When Alice tries to move 30 tokens from Owner to Bob
    Then it fails with InsufficientAllowance
    And Bob holds 30 tokens
