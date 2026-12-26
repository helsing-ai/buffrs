## buffrs add

Adds a new dependency to the package manifest.

### Synopsis

`buffrs add --registry <REGISTRY> <DEPENDENCY>`

### Description

The add command is the recommended way to include a new dependency in the
current package. It modifies the local manifest file and will overwrite a
pre-existing entry for the same dependency package if it exists.

#### Dependency locator format

The dependency should be specified with the repository, name and version
according to the following format:

```
<repository>/<package>[@<version>]
```

Note: the version can be omitted (or set to `@latest`), in which case 
it will default to the latest stable version of this artifact in the registry,
or the latest pre-release if no stable version exists.

The repository name should adhere to lower-kebab case (e.g. `my-buffrs-repo`).
The package name has its own set of constraints as detailed in [Package Name
Specification](../reference/pkgid-spec.md). When specified, the version must be a valid
[SemVer requirement](../reference/semver.md). Both exact pins (`=1.2.3`) and
range operators (`^1.0.0`, `~2.1.0`, `>=1.5.0`, etc.) are supported. During
`buffrs install`, the resolver queries the registry and selects the highest
available version that satisfies the requirement, then records the concrete
version in the lockfile for reproducibility.

#### Lockfile interaction

Currently adding a new dependency won't automatically update the lockfile
(`Proto.lock`). This is planned to change, but for now follow up
with [`buffrs install`](buffrs-install.md) after adding a new dependency to make
sure your lockfile is kept in sync.