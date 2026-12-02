# 0039: An onion layout for hexagonal and clean architectures

Status: accepted, 2026-12-02 (REQ-147). Adds a concentric shell layout in
`omaspec-render`'s Mermaid layered drawer (`mermaid/layered/onion.rs`), on top
of `omaspec-uml`'s orthogonal router (`graph::route`).

## Context

Hexagonal, ports-and-adapters, clean and onion architectures write nested
subgraphs (`Infrastructure` around `Application` around `Domain`) with primary
adapters driving ports into the core and secondary adapters driven by or
implementing ports out of the core (mermaid-js issue #8929). Standard Sugiyama
layering (`dagre`, `ELK`, and Omaspec's `graph::open`) stacks those subgraphs
along one axis, turning rings around a core into a tall column where inbound
and outbound adapters sit in the same band or pull the core apart.

## Decision

1. **Opt-in by `layout: onion`, or automatic on concentric ring subgraphs.**
   When a Mermaid flowchart sets `config: { layout: onion }` in front matter
   or `%%{init}%%`, or when its subgraphs form concentric rings around a single
   innermost core subgraph with both inbound and outbound adapters outside the
   core and no sibling subgraphs competing at the root, the flowchart is laid
   out as concentric shells (`onion::try_lay`); anything else falls through to
   the existing Sugiyama layout unchanged.
2. **Inbound on the left, core in the center, outbound on the right.**
   Adapters outside the core are classified by how their edges meet the inner
   rings: nodes whose directed dependencies lead into the core (primary /
   driving adapters: HTTP controllers, CLI, consumers) stand in their ring's
   left column; nodes driven by the core or implementing an inner port via a
   dotted realization arrow (`Adapter -.->|implements| Port`, dependency
   inversion) stand in their ring's right column. Nodes within the core keep
   their left-to-right Sugiyama order.
3. **Inside-out shell sizing and shared orthogonal routing.**
   Each ring's frame wraps the inner ring plus its own title band, left
   inbound column, right outbound column and routing channels. Edges are
   routed with `omaspec_uml::graph::route::route` and labelled with
   `place_labels`, producing the same part IDs ([0037](0037-an-id-for-every-box-and-line.md)),
   sketches, themes and clickable spans as any other flowchart.

## Consequences

- `layout` in Mermaid `config` recognizes `"onion"` alongside `"dagre"` and
  `"elk"` without warning that the setting is ignored.
- Normal flowcharts with sibling subgraphs or one-way pipelines never trigger
  the onion layout unless `layout: onion` is asked for.
