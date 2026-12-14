# npm packages

`build.py` turns the release archives into the packages published to npm:
`typebash` (a node launcher and the `typebash` module types) and one
`typebash-<os>-<cpu>` package per target, holding its binary, which
`typebash` lists as optional dependencies. `test_build.py` tests both.

The `npm` job of `.github/workflows/release.yml` publishes them after a tag
push, through npm trusted publishing (OIDC): no token is stored.

## First publish of a new package

Trusted publishing cannot create a package, so a new package (the five
above, or a new target) is published once by hand, then trusted:

```sh
npm login
gh release download v0.1.0 --pattern '*.tar.gz' --dir archives
python3 npm/build.py --version 0.1.0 --archives archives --out npm-out > order
while read -r name; do (cd "npm-out/$name" && npm publish --access public); done < order
while read -r name; do
  npm trust github "$name" --repo KayZedd/typebash --file release.yml --allow-publish -y
done < order
```

Run it in a terminal window: npm asks for 2FA there (a browser link, or
`--otp=<code>`), and without a terminal it fails with EOTP. A new version
shows as "validating" on npmjs.com for a minute or so; until then `npm view`
does not find it and publishing it again gives 409. Then rerun the failed
`npm` job; it skips what is already published.
