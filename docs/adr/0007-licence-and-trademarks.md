# 0007: Licence, trademarks and a possible move to the ASF

## Context

Stapelwolk is public on GitHub under Apache-2.0. It reimplements an Apache Software
Foundation project and refers to it by name, and it may be proposed to the ASF later. Open
question 9 asked for the licence and home to be settled and the naming checked against the
[ASF trademark policy](https://www.apache.org/foundation/marks/).

What the policy and its FAQ say, as far as it matters here:

- ASF marks may be used to refer to ASF software when that is needed to identify it, using
  no more of the mark than necessary, and without suggesting sponsorship or endorsement. The
  ASF prefers the full form, "Apache CloudStack".
- ASF names may not be used in the primary or secondary branding of third-party products,
  and modified versions of ASF software must be distributed under a new name.
- ASF product names may not be used as domain names.
- A project that moves to the ASF either donates its trademark or keeps it and picks a new
  name, after a podling name search.

Apache-2.0 section 4(d) requires a derived work to carry the attribution notices from the
original's `NOTICE` file that apply to it. `spec/` holds material derived from Apache
CloudStack: annotation descriptions, the schema and setting descriptions.

## Decision

1. **Licence and home**: Stapelwolk stays an independent Apache-2.0 project, keeping a move to
   the ASF open. A `NOTICE` file carries the Apache CloudStack attribution for `spec/` now,
   and later the notices of anything it bundles, such as the stock UI.
2. **Packaging**: packages are named `stapelwolk-*`, never `cloudstack-*`. The drop-in
   relationship is expressed in package metadata (provides, replaces and conflicts with
   `cloudstack-management`), and CloudStack's paths, such as `/etc/cloudstack/management`,
   and ports are kept because they are functional interfaces, not branding.
3. **References**: CloudStack is mentioned as a factual description of what Stapelwolk is
   compatible with, using the full "Apache CloudStack" name on first or most prominent use,
   with the disclaimer that Stapelwolk is not affiliated with or endorsed by the ASF. It is
   never used in product names, logos, taglines or domain names.
4. **Provenance**: every commit carries a Developer Certificate of Origin sign-off
   (`Signed-off-by`, `git commit -s`). CI checks dependency licences with `cargo-deny` and
   rejects licences the ASF does not allow in its releases (its "Category X", such as GPL and
   AGPL).

## Consequences

- If Stapelwolk is proposed to the ASF, the copyright holders can sign a Software Grant with a
  clear record of who contributed what. Where an employer owns rights in contributed work, it
  signs as well.
- The roadmap's packaging item changes: Stapelwolk replaces the `cloudstack-management`
  package through package metadata, under its own name.
- Whether to add a `cloudstack-management` alias for the systemd service is decided with the
  packaging. It is a borderline use and may need confirmation from the ASF.
- Registering "Stapelwolk" as a trademark is not planned. At a move to the ASF the name would
  go through the podling name search.
