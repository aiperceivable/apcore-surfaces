# APCore Surfaces for Python

Install the Toolkit with `pip install apcore-surfaces`. Add extras for the adapters you use, for example `pip install 'apcore-surfaces[mcp,a2a,cli]'`.

Run development commands from `python/`.

```sh
uv sync --locked --all-extras
uv run --no-sync python -m pytest
uv build
```

[APCore Surfaces documentation](https://surfaces.apstack.org/)
