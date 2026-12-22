# ferrypost

Plans uploads to a storage backend. `ferrypost` works out where each file
goes and prints one `PUT` line per file, which the transfer script carries
out. It opens no connection itself.

    ferrypost [FLAGS] FILE...
    ferrypost --show

`--show` prints the settings in effect and stops.

## Backends

| Name      | Also accepted | Built-in endpoint                |
|-----------|---------------|----------------------------------|
| `harbor`  | `hb`          | `https://put.harbor.example.org` |
| `lagoon`  | `lg`          | `https://in.lagoon.example.net`  |
| `granary` | `gr`          | `https://granary.example.com/v2` |

`harbor` is used when neither a flag nor the settings file names one.

## Settings file

`~/.config/ferrypost/settings`, or the file `FERRYPOST_SETTINGS` names:

    # comments and blank lines are fine
    backend = lagoon
    endpoint = https://store.example.org:9000
    folder = photos/2026
    retries = 5

- `backend`: the backend to use.
- `endpoint`: your own address for that backend, in place of the built-in
  one. It needs a `backend` line in the same file.
- `folder`: the folder to upload into, on any backend. Default: the top.
- `retries`: attempts per file, 0 to 20, on any backend. Default: 3.

## Flags

`--backend NAME`, `--endpoint URL`, `--folder PATH`, `--retries N`, each also
as `--flag=value`. A flag applies to that run only and beats the settings
file.
