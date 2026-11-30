Feature: Counting
  Scenario: adding one
    Given the counter is 0
    When I add 1
    Then the counter is 1
