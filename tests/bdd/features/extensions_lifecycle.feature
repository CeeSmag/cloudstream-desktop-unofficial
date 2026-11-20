Feature: Extension repository and plugin lifecycle

  Scenario: Add repository, install plugin, toggle trust, and uninstall
    Given a clean app data directory with a local SQLite database
    And a remote repository "MainRepo" offering plugin "SampleCine" providing "SampleCineProvider"
    When the user adds the repository "MainRepo"
    And the user installs plugin "SampleCine" from "MainRepo"
    Then provider "SampleCineProvider" is discovered and untrusted
    When the user marks plugin "SampleCine" as trusted
    Then plugin "SampleCine" is recorded as trusted and reloaded in trusted mode
    When the user marks plugin "SampleCine" as untrusted
    Then plugin "SampleCine" is recorded as untrusted and reloaded in sandboxed mode
    When the user uninstalls plugin "SampleCine"
    Then provider "SampleCineProvider" is no longer offered and no extensions remain installed
