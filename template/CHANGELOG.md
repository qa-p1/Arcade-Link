# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- The window uses the design kit: a page head, a search, a list and an empty state to build on.
- `--quit` closes the running app. Quit from Arcade Tools works too.
- Tests for the manifest, the search, Escape and what a second launch asks for.

### Changed
- Arcade Link 1.5.0, for the crate and the reusable workflows.

### Fixed
- Starting the app a second time brings its window forward. Before, the running app refused the request and nothing
  happened.

## [0.1.0]

### Added
- The template app: Link registration, `--status`, single instance, crash reports, Escape steps back.
