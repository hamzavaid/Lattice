# Known discrepancies and verification limits

Use this register when a reader could reasonably mistake a design example or partial check for working behavior. See [FUTURE.md](FUTURE.md) for the feature roadmap.

| Area | Current evidence | What resolves it |
| --- | --- | --- |
| Desktop prototype | The design reference uses sample agents, projects, and tasks. Its simulated 54% savings figure is an illustration. | [Live desktop data #41](https://github.com/hamzavaid/Lattice/issues/41) and [controlled comparisons #52](https://github.com/hamzavaid/Lattice/issues/52) |
| Memory status | The prototype presents a single status field. The approved model tracks evidence quality separately from whether a record is active, superseded, or archived. | [Validation #18](https://github.com/hamzavaid/Lattice/issues/18) and [memory inspection #42](https://github.com/hamzavaid/Lattice/issues/42) must preserve both dimensions. |
| Client compatibility | Codex and Claude Code are intended integration targets. There is no verified client/version matrix. | [Cross-client checks #39](https://github.com/hamzavaid/Lattice/issues/39) using real clients and disposable profiles |
| Platform coverage | Windows, Linux, and macOS are release requirements. No install or upgrade evidence is available. | [Candidate packaging #53](https://github.com/hamzavaid/Lattice/issues/53) and [release verification #55](https://github.com/hamzavaid/Lattice/issues/55) on each platform |

For a new discrepancy, record the affected revision, observed outcome, expected behavior, and a reproducible check or issue link. Remove or resolve entries once evidence closes the gap. Keep sensitive reports private under [SECURITY.md](SECURITY.md).
