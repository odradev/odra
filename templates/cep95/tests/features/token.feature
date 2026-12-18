# The scenarios of MyToken. Write the ones of your contract here, one feature file per subject;
# the steps they use are in tests/steps/.
Feature: MyToken
  A CEP-95 token: the owner of the contract mints, holders transfer and burn their tokens.

  Background:
    Given MyToken is deployed by Owner

  Scenario: The owner of the contract mints a token to a holder
    When Owner mints token 1 to Alice
    Then Alice owns token 1
    And Alice holds 1 token

  Scenario: Nobody else mints
    When Alice tries to mint token 1 to Alice
    Then it fails with CallerNotTheOwner
    And Alice holds 0 tokens

  Scenario: A holder transfers a token
    Given Owner minted token 1 to Alice
    When Alice transfers token 1 to Bob
    Then Bob owns token 1
    And Alice holds 0 tokens

  Scenario: Only the holder burns a token
    Given Owner minted token 1 to Alice
    When Bob tries to burn token 1
    Then it fails with NotAnOwnerOrApproved
    When Alice tries to burn token 1
    Then it succeeds
    And token 1 does not exist
