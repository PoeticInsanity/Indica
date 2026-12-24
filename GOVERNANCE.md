# Governance

How the Indica project is run: who maintains it, how decisions are made, and how branches and versions are managed.

## Roles

| Role | Who | Responsibilities |
| --- | --- | --- |
| **Project lead** | The owner of the Indica repository on the forge | Product direction, the brand, licensing, releases and their signing keys, and the final word when maintainers disagree. Appoints and removes maintainers. |
| **Maintainers** | The members of the organization's Maintainers team | Review and merge pull requests, triage issues, keep `main` releasable, run the release checks. |
| **Moderators** | The moderators of the project's community spaces | Enforce the [Code of Conduct](CODE_OF_CONDUCT.md) in every community space. |
| **Contributors** | Anyone whose change is merged | Follow [CONTRIBUTING.md](CONTRIBUTING.md). |

A contributor with a sustained record of good changes and reviews may be invited to become a maintainer. A maintainer
who has been inactive for six months returns to contributor and may come back at any time.

## Decision making

- **Day-to-day changes** are decided in review: one maintainer's approval merges a pull request
  ([review rules](CONTRIBUTING.md#review-rules)).
- **Larger changes** (new features, architecture, new dependencies, changes to defaults) start as an issue. They are
  decided by lazy consensus among maintainers: a proposal stands when no maintainer objects within five working days.
- **Reserved decisions** need the project lead's approval: the license and the additional terms in `NOTICE`, the
  brand and visual identity, distribution and updates, the security policy, the [asset policy](engine/docs/asset-policy.md),
  and the release schedule.
- When consensus fails, the project lead decides and records the reason in the issue.

## Branches

| Branch | Rules |
| --- | --- |
| `main` | Protected. Always builds and is releasable. Changes land only through reviewed pull requests, with a linear history (squash or rebase). No direct pushes, no force pushes, no deletion. |
| `release/X.Y` | Created only when a patch release must ship while `main` has moved on. Takes cherry-picked fixes from `main`; protected like `main`. |
| Topic branches | `feat/…`, `fix/…`, `perf/…`, `refactor/…`, `docs/…`, `build/…`, `chore/…`. Short-lived, deleted after merge. |

## Versioning and releases

- Indica follows [Semantic Versioning](https://semver.org/): `MAJOR.MINOR.PATCH`. Pre-releases carry `-beta.N` or
  `-test.N`.
- Every release is an annotated `vX.Y.Z` tag on `main` (or on its `release/X.Y` branch), created by the owner's
  account, the only one allowed to create `v*` tags. Tags are never moved or deleted.
- Channels: stable, beta (`-beta.N`) and testers (`-test.N`).
- Only the owner's account can push the `downloads` branch, where the launcher reads the SHA-256 of each release's update;
  a release goes online once its files are there.
- The steps of a release are in [CONTRIBUTING.md](CONTRIBUTING.md#release-process); its changes go into
  [CHANGELOG.md](CHANGELOG.md).

## Changes to this document

Changes to this file follow the reserved-decision rule: they need the project lead's approval.
