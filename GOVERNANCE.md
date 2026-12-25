# Governance

How the Indica project is run: who decides, how a change gets in, and how branches and versions are managed.

## Roles

- **Project lead:** the owner of this repository on the forge. Decides the direction of the product, the brand, the
  license and the releases, has the final word, and chooses the maintainers.
- **Maintainers:** the accounts with write access to this repository. They answer issues, review pull requests and take
  accepted changes into the next version.
- **Moderators:** the moderators of the project's community spaces. They enforce the
  [Code of Conduct](CODE_OF_CONDUCT.md) in every community space.
- **Contributors:** anyone who opens an issue or a pull request. They follow [CONTRIBUTING.md](CONTRIBUTING.md).

A contributor with a sustained record of good changes may be invited to become a maintainer.

## Decisions

- **Fixes and small changes** are decided in their pull request, by the maintainer who reviews it.
- **Larger changes** (new features, architecture, new dependencies, changes to defaults) start as an issue. The decision
  and its reason are written there before the code is.
- **Reserved to the project lead:** the license and the additional terms in `NOTICE`, the brand and visual identity,
  distribution and updates, the security policy, the [asset policy](engine/docs/asset-policy.md), the release schedule
  and this document.

## Branches

- **`main`** holds the source of the published version. Protected: a pull request targets it, and the maintainers take
  accepted changes into the next version ([what happens next](CONTRIBUTING.md#what-happens-next)).
- **`downloads`** holds what the launcher reads there to update itself, made again as one commit at each release; the
  large files are attached to the releases. Protected: no commit by hand, no pull request.

Work on a change happens in a branch of your own fork.

## Versions

- Indica follows [Semantic Versioning](https://semver.org/): `MAJOR.MINOR.PATCH`. Release candidates and other
  pre-releases carry a suffix such as `-rc.N`.
- Each published version is a `vX.Y.Z` tag on `main`. Only the owner's account can create `v*` tags and push the
  `downloads` branch.
- The changes of each version are in [CHANGELOG.md](CHANGELOG.md); how a version is made and how the launcher checks an
  update are in [Releases and updates](docs/releases.md).
