# The scenarios of Flipper. Write the ones of your contract here, one feature file per subject;
# the steps they use are in tests/steps/.
Feature: Flipper
  A switch anyone can flip or set.

  Background:
    Given Flipper is deployed

  Scenario: A new flipper is off
    Then it is false

  Scenario: Every flip turns it over
    When Alice flips it
    Then it is true
    When Bob flips it
    Then it is false

  Scenario: Setting it gives the value set
    When Alice sets it to true
    Then it is true
