# Governance

How the Coroq project is run: who decides, how a change gets in, and how branches and versions are managed.

## Roles

| Role | Who | What they do |
| --- | --- | --- |
| **Project lead** | The owner of this repository on the forge | Decides the direction of the product, the brand, the license and the releases, has the final word, and chooses the maintainers. |
| **Maintainers** | The accounts with write access to this repository | Answer issues, review pull requests and take accepted changes into the next version. |
| **Moderators** | The moderators of the [Coroq Fluxer server](https://fluxer.gg/ofsm2vQL) | Enforce the [Code of Conduct](CODE_OF_CONDUCT.md) in every community space. |
| **Contributors** | Anyone who opens an issue or a pull request | Follow [CONTRIBUTING.md](CONTRIBUTING.md). |

A contributor with a sustained record of good changes may be invited to become a maintainer.

## Decisions

- **Fixes and small changes** are decided in their pull request, by the maintainer who reviews it.
- **Larger changes** (new features, architecture, new dependencies, changes to defaults) start as an issue. The decision
  and its reason are written there before the code is.
- **Reserved to the project lead:** the license and the additional terms in `NOTICE`, the brand and visual identity,
  distribution and updates, the security policy, the [asset policy](engine/docs/asset-policy.md), the release schedule
  and this document.

## Branches

| Branch | What it holds |
| --- | --- |
| `main` | The source of the published version. Protected: a pull request targets it, and the maintainers take accepted changes into the next version ([what happens next](CONTRIBUTING.md#what-happens-next)). |
| `downloads` | The files of the releases, read by the launcher to update itself. Protected: no commit by hand, no pull request. |

Work on a change happens in a branch of your own fork.

## Versions

- Coroq follows [Semantic Versioning](https://semver.org/): `MAJOR.MINOR.PATCH`. Pre-releases carry `-beta.N` or
  `-test.N`.
- Each published version is a `vX.Y.Z` tag on `main`. Only the owner's account can create `v*` tags and push the
  `downloads` branch.
- The changes of each version are in [CHANGELOG.md](CHANGELOG.md); how a version is made and how the launcher checks an
  update are in [Releases and updates](docs/releases.md).
