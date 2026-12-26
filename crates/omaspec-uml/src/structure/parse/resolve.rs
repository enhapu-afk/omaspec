//! Relation registration, element lookup, link placement, and member resolution.

use super::*;

impl Parser {
    pub(super) fn add_relation(&mut self, rel: RawRel, line: usize) -> Result<(), Declined> {
        let mut rel = rel;
        // PlantUML draws a dotted line (`~~`) in a description diagram
        // alone, and refuses one in a class diagram, or where a class is
        // declared.
        if rel.arrow.tilde && (self.classes || self.class_only) {
            return Err(Declined::at(
                line,
                "a line of tildes (`~~`) is a description diagram's",
            ));
        }
        if rel.arrow.loose && !self.classes {
            return Err(Declined::refused(
                line,
                "PlantUML reads a direction in short with no more of the arrow (`-r>`) in a class diagram alone",
            ));
        }
        // A qualifier is a class diagram's, and not beside a circle's end,
        // as PlantUML reads it.
        if rel.arrow.qualifiers.iter().any(Option::is_some) {
            if !self.classes {
                return Err(Declined::at(
                    line,
                    "PlantUML reads no qualifier on a line of a description diagram",
                ));
            }
            if [&rel.from, &rel.to]
                .iter()
                .any(|raw| raw.shape == Some(Shape::Lollipop))
            {
                return Err(Declined::at(
                    line,
                    "PlantUML reads no qualifier on a line to a circle",
                ));
            }
        }
        // `foo -() bar`, `bar ()- foo`: in a class diagram each such line
        // makes a circle of its own, named as written and kept under the
        // class at the line's other end, as PlantUML makes it: a class
        // `bar`, or another line's circle, is not it.
        if self.classes {
            let circles = [&rel.from, &rel.to].map(|raw| raw.shape == Some(Shape::Lollipop));
            if circles == [true, true] {
                return Err(Declined::at(
                    line,
                    "PlantUML draws no line from one `()` to another",
                ));
            }
            if let Some(at) = circles.iter().position(|&circle| circle) {
                let other = if at == 0 { &rel.to } else { &rel.from };
                // On a class known by then, by a line of its own: not at a
                // member, nor with a direction, a style or a color, as
                // PlantUML reads it. Anything else is left to it: where its
                // class diagram fails, it may read the file as another.
                let here = self.here();
                let whole = self.find_by(&other.key, Lookup::Key).is_some()
                    || (self.namespaced()
                        && self.find_near(&other.key, Lookup::Line, &here).is_some());
                let member = self.separator.as_deref() != Some("::")
                    && !other.quoted
                    && !whole
                    && other.key.contains("::");
                let styled = rel.arrow.toward.is_some_and(|word| word != BESIDE)
                    || rel.arrow.own.is_some()
                    || rel.arrow.color.is_some()
                    || rel.arrow.hidden
                    || rel.arrow.bold
                    || rel.arrow.dash != Dash::Solid
                    || rel.arrow.style.thickness.is_some();
                let known = whole
                    || self
                        .pending
                        .iter()
                        .any(|item| item.from.key == other.key || item.to.key == other.key);
                // A package in another container than the line: PlantUML
                // draws the circle beside it, a line within a rank that
                // the layout does not lay out of a container.
                let elsewhere = self
                    .find_by(&other.key, Lookup::Key)
                    .or_else(|| self.find_near(&other.key, Lookup::Line, &here))
                    .is_some_and(|path| {
                        self.node(&path).composite && path[..path.len() - 1] != here[..]
                    });
                let why = if member {
                    Some("a circle at a member is not supported yet".to_owned())
                } else if elsewhere {
                    Some("a circle on a package in another package is not supported yet".to_owned())
                } else if styled {
                    Some(
                        "a circle on a line with a direction or a style is not supported yet"
                            .to_owned(),
                    )
                } else if !known {
                    Some(format!(
                        "a circle on `{}`, no class before this line, is not supported yet",
                        other.key
                    ))
                } else {
                    None
                };
                if let Some(why) = why {
                    return Err(Declined::at(line, why));
                }
                // By its class's name as the line writes it, as PlantUML
                // makes it: a whole name (`N.B -() c`) puts it in the
                // class's package, a short one where the line stands.
                let other = other.key.clone();
                let circle = if at == 0 { &mut rel.from } else { &mut rel.to };
                // Named by what it joins (`foo()bar`), a second of the same
                // with `-2`: a line written before it renames none.
                let base = format!("{other}(){}", circle.label);
                let mut key = base.clone();
                let mut n = 1;
                while self.circles.contains(&key) {
                    n += 1;
                    key = format!("{base}-{n}");
                }
                self.circles.insert(key.clone());
                circle.key = key;
                // A quoted name keeps its quotes, as PlantUML shows it.
                if circle.quoted {
                    circle.label = format!("\"{}\"", circle.label);
                }
            }
        }
        // `Foo::field1`: a line to a member of `Foo`, which meets `Foo` at
        // that member's row, unless `::` parts names into packages.
        let mut ends: MemberEnds = [None, None];
        // Not where a box has the whole name (`class std::vector`), nor
        // beside an association's pair.
        let paired = rel.from.pair().is_some() || rel.to.pair().is_some();
        if self.separator.as_deref() != Some("::") && !paired {
            for (at, raw) in [&mut rel.from, &mut rel.to].into_iter().enumerate() {
                // A circle's key is its own (`A::B()x`), no member's.
                if raw.quoted
                    || raw.shape == Some(Shape::Lollipop)
                    || self.find_by(&raw.key, Lookup::Key).is_some()
                {
                    continue;
                }
                // A member by its quoted words is a note's, not a line's:
                // PlantUML refuses the line from one, and reads one at its
                // far end otherwise.
                if raw.key.contains("::\"") {
                    let why = format!(
                        "PlantUML draws no line to a member by its quoted words (`{}`)",
                        snippet(&raw.key)
                    );
                    return Err(match at {
                        0 => Declined::refused(line, why),
                        _ => Declined::at(line, why),
                    });
                }
                // At the last `::`, as PlantUML parts it (`Foo::a::b` is
                // `b` of `Foo::a`).
                let Some((element, member)) = raw.key.rsplit_once("::") else {
                    continue;
                };
                let (element, quoted, wanted) = (element.to_owned(), false, member.to_owned());
                if element.trim().is_empty() || wanted.trim().is_empty() {
                    return Err(Declined::at(
                        line,
                        format!("`{}` names no member", snippet(&raw.key)),
                    ));
                }
                ends[at] = Some((quoted, wanted));
                raw.key.clone_from(&element);
                raw.label = element;
            }
        }
        let place = self.place();
        for raw in [&rel.from, &rel.to] {
            // Pairs like `(Buy, Pay)` may turn out to be either an association
            // class pair or a single use case; `Parser::finish` records their
            // mentions once every declared element is known.
            if raw.pair().is_some() {
                continue;
            }
            if !(raw.shape == Some(Shape::Lollipop) && raw.key.contains("()"))
                && !raw.key.starts_with(UNNAMED)
            {
                self.mentions
                    .push(crate::Mention::used(&raw.key, line).within(&place));
            }
        }
        // A short name finds its class where the line stands, as PlantUML
        // reads it: a `C` declared later is not the line's.
        let here = self.here();
        let (found, strict) = if self.namespaced() {
            // Where names belong to their packages, an end is found, or
            // made in the line's package, as the line is read, as PlantUML
            // does: a later line finds it. A pair and a box written in
            // brackets are found once all is read.
            let mut found = [None, None];
            for (at, raw) in [&rel.from, &rel.to].into_iter().enumerate() {
                // A circle a line makes stands by its class (`N.B()c`).
                let circle = raw.shape == Some(Shape::Lollipop) && raw.key.contains("()");
                if raw.pair().is_some() || !(self.near(raw.shape) || circle) {
                    continue;
                }
                found[at] = match self.find_near(&raw.key, Lookup::Line, &here) {
                    Some(path) => Some(path),
                    None => {
                        let path = self.ensure(raw, &here, line, true)?;
                        // Made by this line: a note without `of` after it
                        // is on it.
                        self.named.remove(&raw.key);
                        Some(path)
                    }
                };
            }
            let strict = [found[0].is_none(), found[1].is_none()];
            (found, strict)
        } else {
            let found = [&rel.from, &rel.to].map(|raw| {
                self.find_by(&raw.key, Lookup::Key)
                    .is_none()
                    .then(|| self.find(&raw.key))
                    .flatten()
            });
            (
                found,
                [&rel.from, &rel.to].map(|raw| self.find(&raw.key).is_none()),
            )
        };
        self.named_by_line(&rel.from, found[0].as_ref());
        self.named_by_line(&rel.to, found[1].as_ref());
        let home = self.here();
        self.pending.push(Pending {
            from: rel.from,
            to: rel.to,
            members: ends,
            style: rel.arrow.style.clone(),
            own: rel.arrow.own.clone(),
            qualifiers: rel.arrow.qualifiers.clone(),
            from_card: rel.from_card,
            to_card: rel.to_card,
            from_head: rel.arrow.from_head,
            to_head: rel.arrow.to_head,
            dash: rel.arrow.dash,
            bold: rel.arrow.bold,
            hidden: rel.arrow.hidden,
            toward: rel.arrow.toward,
            color: rel.arrow.color,
            label: rel.label,
            line,
            home,
            strict,
            found,
            note: None,
        });
        Ok(())
    }

    pub(super) fn add_field(
        &mut self,
        name: RawName,
        member: Member,
        line: usize,
    ) -> Result<(), Declined> {
        let place = self.place();
        if !name.key.starts_with(UNNAMED) {
            self.mentions
                .push(crate::Mention::used(&name.key, line).within(&place));
        }
        let home = self.here();
        let path = self.ensure(&name, &home, line, false)?;
        self.named_by_line(&name, Some(&path));
        let node = self.node_mut(&path);
        if node.composite {
            return Err(Declined::at(
                line,
                "a member on a package is not supported yet",
            ));
        }
        if node.data.is_some() {
            return Err(Declined::at(
                line,
                "a member on a `json` element is not supported yet",
            ));
        }
        node.members.push(member);
        self.last = Some(path);
        Ok(())
    }

    /// The box `raw` names from a line at `home`, made where there is
    /// none; `strict`, by its key alone ([`Pending::strict`]).
    pub(super) fn ensure(
        &mut self,
        raw: &RawName,
        home: &[usize],
        line: usize,
        strict: bool,
    ) -> Result<Vec<usize>, Declined> {
        let shape = raw.shape.unwrap_or(Shape::Class);
        // `a.b.C` named by a line: in the packages its name gives.
        let (home, label) = match self.qualified(&raw.key, shape, home, line)? {
            Some((packages, last)) => {
                if let Some(path) = self.child(&packages, &raw.key, &last) {
                    self.upgrade(&path, raw, line)?;
                    return Ok(path);
                }
                (packages, short_label(&raw.label, &raw.key, &last))
            }
            None => {
                let lookup = if strict { Lookup::Key } else { Lookup::Line };
                if let Some(path) = self.find_from(&raw.key, lookup, home, raw.shape) {
                    self.upgrade(&path, raw, line)?;
                    return Ok(path);
                }
                (home.to_vec(), raw.label.clone())
            }
        };
        let home = home.as_slice();
        let index = self.container(home).nodes.len();
        self.container_mut(home).nodes.push(Element {
            key: raw.key.clone(),
            label: text_at(&label, line),
            stereotypes: Vec::new(),
            members: Vec::new(),
            shape,
            fill: None,
            line_color: None,
            thickness: None,
            text_color: None,
            border_dash: None,
            header: None,
            data: None,
            described: false,
            visibility: None,
            hidden_stereotypes: Vec::new(),
            business: raw.business,
            explicit: false,
            composite: false,
            children: Group::default(),
            link: None,
            hidden: false,
            spot: SpotKind::of_shape(shape).map(Spot::of),
            line,
        });
        let mut path = home.to_vec();
        path.push(index);
        Ok(path)
    }

    pub(super) fn upgrade(
        &mut self,
        path: &[usize],
        raw: &RawName,
        line: usize,
    ) -> Result<(), Declined> {
        self.node_mut(path).business |= raw.business;
        let Some(shape) = raw.shape else {
            return Ok(());
        };
        let classes = self.classes;
        let node = self.node_mut(path);
        // An interface and its circle are one ([`lollipops`]).
        let circle = |s| matches!(s, Shape::Interface | Shape::Lollipop);
        if node.shape == shape || circle(node.shape) && circle(shape) {
            if shape == Shape::Lollipop {
                node.shape = shape;
            }
            return Ok(());
        }
        if node.explicit {
            if !classes {
                return Ok(());
            }
            return Err(Declined::at(
                line,
                format!("`{}` is already a {}", raw.key, shape_word(node.shape)),
            ));
        }
        node.shape = shape;
        node.label = text_at(&raw.label, line);
        node.spot = SpotKind::of_shape(shape).map(Spot::of);
        Ok(())
    }

    pub(super) fn find(&self, name: &str) -> Option<Vec<usize>> {
        self.find_by(name, Lookup::Line)
    }

    /// Whether names belong to the packages they stand in, as in a class
    /// diagram whose names part (`a.C` and `b.C` are two classes); in a
    /// description diagram, or under `set separator none`, a name is the
    /// whole diagram's.
    pub(super) fn namespaced(&self) -> bool {
        self.classes && self.separator.is_some()
    }

    /// Whether a box of `shape` (one a line or a note names, a class
    /// unless it says more) belongs to its package: a class, an interface
    /// and their kin of a diagram whose names do; anything else, an actor
    /// or a component under `allowmixing`, is the whole diagram's, as in
    /// PlantUML.
    pub(super) fn near(&self, shape: Option<Shape>) -> bool {
        self.namespaced() && shape.is_none_or(|shape| SpotKind::of_shape(shape).is_some())
    }

    /// The box `name` names, written in the package at `home`
    /// ([`Self::find_near`] where it belongs to its package, [`Self::near`]).
    pub(super) fn find_from(
        &self,
        name: &str,
        lookup: Lookup,
        home: &[usize],
        shape: Option<Shape>,
    ) -> Option<Vec<usize>> {
        if self.near(shape) {
            self.find_near(name, lookup, home)
        } else {
            self.find_by(name, lookup)
        }
    }

    /// The box `name` names in the package at `home`, as PlantUML finds
    /// it where names belong to their packages: there, by its key or as
    /// the whole name made there (`a.b.C` in `a.b`); else, for a line that
    /// finds what stands already ([`Lookup::Line`]), the one box of that
    /// name anywhere. A declaration and a line that came first make one
    /// in their own package.
    pub(super) fn find_near(
        &self,
        name: &str,
        lookup: Lookup,
        home: &[usize],
    ) -> Option<Vec<usize>> {
        fn every(
            group: &Group,
            path: &mut Vec<usize>,
            named: &dyn Fn(&Element) -> bool,
            found: &mut Vec<Vec<usize>>,
        ) {
            for (index, node) in group.nodes.iter().enumerate() {
                path.push(index);
                if named(node) {
                    found.push(path.clone());
                }
                every(&node.children, path, named, found);
                path.pop();
            }
        }
        let sep = self.separator.as_deref().unwrap_or(".");
        // A whole name (`a.C`): a box of no class's kind by it, as the
        // whole diagram's (`note "x" as a.N`); a class through its
        // packages, from where the line stands, else from the top.
        if name.contains(sep) {
            let mut found = Vec::new();
            fn keyed(
                group: &Group,
                path: &mut Vec<usize>,
                name: &str,
                found: &mut Vec<Vec<usize>>,
            ) {
                for (index, node) in group.nodes.iter().enumerate() {
                    path.push(index);
                    if node.key == name
                        && SpotKind::of_shape(node.shape).is_none()
                        && !node.composite
                    {
                        found.push(path.clone());
                    }
                    keyed(&node.children, path, name, found);
                    path.pop();
                }
            }
            keyed(&self.root, &mut Vec::new(), name, &mut found);
            if let [path] = found.as_slice() {
                return Some(path.clone());
            }
            // From the top where its first package stands there, as
            // PlantUML finds it, else from where it is written.
            let first = name.split(sep).next().unwrap_or(name);
            let at_top = self
                .root
                .nodes
                .iter()
                .any(|node| node.composite && node.key == first);
            return if at_top {
                self.through_from(&[], name)
            } else {
                self.through_from(home, name)
                    .or_else(|| self.through_from(&[], name))
            };
        }
        let whole = format!("{sep}{name}");
        // By its name, or as the whole name made (`a.C` of `C`); an
        // alias's words (`"User" as U1`) name no box.
        let named = |node: &Element| {
            node.key == name || (node.label.value == name && node.key.ends_with(&whole))
        };
        let here = named;
        if let Some(at) = self.container(home).nodes.iter().position(here) {
            return Some([home, &[at]].concat());
        }
        if lookup != Lookup::Line {
            return None;
        }
        let mut found = Vec::new();
        every(&self.root, &mut Vec::new(), &named, &mut found);
        match found.len() {
            1 => found.pop(),
            _ => None,
        }
    }

    /// The box `name` names: by its key; else, unless `lookup` takes keys
    /// alone, by its label where one box alone has it, a class made from
    /// a whole name (`net.Socket`) not for a declaration
    /// ([`Lookup::Declared`]), as PlantUML finds them.
    pub(super) fn find_by(&self, name: &str, lookup: Lookup) -> Option<Vec<usize>> {
        if let Some(path) = self.find_in(&self.root, &[], name, true) {
            return Some(path);
        }
        if lookup == Lookup::Key {
            return None;
        }
        let mut found = Vec::new();
        self.labeled(&self.root, &mut Vec::new(), name, lookup, &mut found);
        match found.len() {
            1 => found.pop(),
            _ => None,
        }
    }

    pub(super) fn labeled(
        &self,
        group: &Group,
        path: &mut Vec<usize>,
        name: &str,
        lookup: Lookup,
        found: &mut Vec<Vec<usize>>,
    ) {
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            let made = self.separator.as_ref().is_some_and(|sep| {
                node.key != node.label.value
                    && node.key.ends_with(&format!("{sep}{}", node.label.value))
            });
            if node.label.value == name && node.key != name && !(made && lookup == Lookup::Declared)
            {
                found.push(path.clone());
            }
            self.labeled(&node.children, path, name, lookup, found);
            path.pop();
        }
    }

    pub(super) fn find_in(
        &self,
        group: &Group,
        path: &[usize],
        name: &str,
        by_key: bool,
    ) -> Option<Vec<usize>> {
        for (index, node) in group.nodes.iter().enumerate() {
            let hit = if by_key {
                node.key == name
            } else {
                node.label.value == name && node.key != name
            };
            let mut next = path.to_vec();
            next.push(index);
            if hit {
                return Some(next);
            }
            if let Some(found) = self.find_in(&node.children, &next, name, by_key) {
                return Some(found);
            }
        }
        None
    }

    pub(super) fn place_link(
        &mut self,
        from: Vec<usize>,
        to: Vec<usize>,
        item: &Pending,
    ) -> Result<(), Declined> {
        if from.is_empty() || to.is_empty() {
            return Err(Declined::at(item.line, "a line needs two elements"));
        }
        // Each end's member on its box, by its place there; `hide` keeps
        // the place to the members it leaves.
        let place = |path: &[usize], end: &Option<(bool, String)>| {
            let (quoted, name) = end.as_ref()?;
            self.node(path)
                .members
                .iter()
                .position(|m| member_is(m, *quoted, name))
        };
        let members = [place(&from, &item.members[0]), place(&to, &item.members[1])];
        // A qualifier where the layout keeps no room for it: on a line from
        // a box to itself, at a package, or between packages (below).
        let qualified = item.qualifiers.iter().any(Option::is_some);
        if qualified {
            let why = if from == to {
                Some("a qualifier on a line from a box to itself is not supported yet")
            } else if self.node(&from).composite || self.node(&to).composite {
                Some("a qualifier on a line at a package is not supported yet")
            } else {
                None
            };
            if let Some(why) = why {
                return Err(Declined::at(item.line, why));
            }
        }
        // A line's own style after its far end, but on a line to a note,
        // as PlantUML takes it.
        let (mut color, mut dash, mut bold, mut style) =
            (item.color.clone(), item.dash, item.bold, item.style.clone());
        let noted = [&from, &to]
            .iter()
            .any(|path| self.node(path).shape == Shape::Note);
        if let Some(own) = item.own.as_deref().filter(|_| !noted) {
            own_style(own, (&mut color, &mut dash, &mut bold), &mut style);
        }
        let link = |from: usize, to: usize| Link {
            from,
            to,
            label: item.label.as_ref().map(|text| text_at(text, item.line)),
            from_card: item.from_card.clone(),
            to_card: item.to_card.clone(),
            from_head: item.from_head,
            to_head: item.to_head,
            color: color.clone(),
            dash,
            bold,
            hidden: item.hidden,
            level: None,
            line: item.line,
            label_before: None,
            note: item.note.clone(),
            members,
            style: style.clone(),
            qualifiers: item.qualifiers.clone(),
        };
        if from == to {
            let index = *from.last().expect("a path");
            let home = from[..from.len() - 1].to_vec();
            self.container_mut(&home).edges.push(link(index, index));
            return Ok(());
        }
        // A direction along the flow ranks the two, against it from the
        // second box to the first, heads and multiplicities with it;
        // across it the second box stands in the rank of the first, on
        // that side: held there by a hidden line (docs/adr/0021), joined
        // there by one that is drawn (docs/adr/0027).
        // The words are said as if the flow ran down, and turn with it:
        // where it runs to the right, `-down->` runs along it, as the Java
        // PlantUML lays it.
        let along = match item.toward {
            None => true,
            Some(ACROSS | BESIDE) => false,
            Some(word) => matches!(word, "down" | "up"),
        };
        let forward = item
            .toward
            .is_none_or(|word| matches!(word, "down" | "right" | ACROSS | BESIDE));
        let turned = |from: usize, to: usize| {
            let base = link(to, from);
            let [a, b] = base.qualifiers;
            Link {
                from_head: item.to_head,
                to_head: item.from_head,
                from_card: item.to_card.clone(),
                to_card: item.from_card.clone(),
                members: [members[1], members[0]],
                qualifiers: [b, a],
                style: base.style.reversed(),
                ..base
            }
        };
        let home = &from[..from.len() - 1];
        if to.len() == from.len() && to.starts_with(home) {
            let from_i = *from.last().expect("a path");
            let to_i = *to.last().expect("a path");
            let group = self.container_mut(home);
            match (along, forward) {
                (true, true) => group.edges.push(link(from_i, to_i)),
                (true, false) => group.edges.push(turned(from_i, to_i)),
                (false, after) if item.hidden => group.held.push(crate::graph::hold::Held {
                    line: item.line,
                    index: to_i,
                    beside: from_i,
                    word: crate::graph::hold::Word::beside(after),
                }),
                (false, after) => group.edges.push(Link {
                    level: Some(after),
                    ..link(from_i, to_i)
                }),
            }
            return Ok(());
        }
        if !along && item.toward != Some(BESIDE) && item.hidden && item.toward == Some(ACROSS) {
            // `together` holds the boxes of one package alone; across
            // packages they stand where the layout puts them.
            return Ok(());
        }
        let Some((depth, a, b)) = holding(&from, &to) else {
            return Err(Declined::at(
                item.line,
                "a line between a box and something inside it is not supported yet",
            ));
        };
        if qualified {
            return Err(Declined::at(
                item.line,
                "a qualifier on a line between packages is not supported yet",
            ));
        }
        let crossing = if a == b {
            Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow: link(a, b),
            }
        } else if !along && item.toward != Some(BESIDE) {
            Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow: Link {
                    level: Some(forward),
                    ..link(a, b)
                },
            }
        } else if forward {
            Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow: link(a, b),
            }
        } else {
            Crossing {
                from: to[depth..].to_vec(),
                to: from[depth..].to_vec(),
                arrow: turned(a, b),
            }
        };
        self.container_mut(&from[..depth]).crossings.push(crossing);
        Ok(())
    }

    pub(super) fn place_notes(&mut self) -> Result<(), Declined> {
        for note in std::mem::take(&mut self.raw_notes) {
            let found = match &note.at {
                Some(at) => Some(at.clone()),
                None if note.keyed => Some(
                    self.find_from(&note.target, Lookup::Key, &note.home, None)
                        .ok_or_else(|| {
                            Declined::at(note.line, format!("`{}` is not an element", note.target))
                        })?,
                ),
                None => self.find_from(&note.target, Lookup::Line, &note.home, None),
            };
            let (path, member) = match found {
                Some(path) => (path, None),
                None => match self.through_packages(&note.target) {
                    Some(path) => (path, None),
                    None => self.member_of(&note.target, &note.home, note.line)?,
                },
            };
            let index = *path.last().expect("a path");
            let home = path[..path.len() - 1].to_vec();
            if let Some((quoted, wanted)) = member {
                self.on_members.push((note.line, quoted, wanted));
            }
            self.container_mut(&home).notes.push(Note {
                target: index,
                member: None,
                side: note.side,
                text: note.text,
                line: note.line,
                fill: note.fill,
                line_color: note.line_color,
            });
        }
        Ok(())
    }

    /// Each note on a member, on the member's place among those `hide`
    /// left; one whose member is hidden is on its element.
    pub(super) fn resolve_members(&mut self) {
        fn walk(group: &mut Group, wanted: &[(usize, bool, String)]) {
            for note in &mut group.notes {
                let Some((_, quoted, name)) = wanted.iter().find(|(line, ..)| *line == note.line)
                else {
                    continue;
                };
                note.member = group.nodes.get(note.target).and_then(|node| {
                    node.members
                        .iter()
                        .position(|m| member_is(m, *quoted, name))
                });
            }
            for node in &mut group.nodes {
                walk(&mut node.children, wanted);
            }
        }
        let wanted = std::mem::take(&mut self.on_members);
        if !wanted.is_empty() {
            walk(&mut self.root, &wanted);
        }
    }

    /// The element and the member a note's `A::count` or
    /// `A::"start(int ms)"` names, as PlantUML finds it: a member by its
    /// name, or by its words where they are quoted; whether they are, and
    /// the name or the words.
    #[allow(clippy::type_complexity)]
    pub(super) fn member_of(
        &self,
        target: &str,
        home: &[usize],
        line: usize,
    ) -> Result<(Vec<usize>, Option<(bool, String)>), Declined> {
        let missing = || Declined::at(line, format!("`{target}` is not an element"));
        let (element, member) = match target.find("::\"") {
            Some(at) => (&target[..at], &target[at + 2..]),
            None => target.rsplit_once("::").ok_or_else(missing)?,
        };
        let path = self
            .find_from(element.trim(), Lookup::Line, home, None)
            .ok_or_else(missing)?;
        let (quoted, wanted) = match member.trim().strip_prefix('"') {
            Some(inner) => (true, inner.strip_suffix('"').unwrap_or(inner)),
            None => (false, member.trim()),
        };
        let index = self
            .node(&path)
            .members
            .iter()
            .position(|m| member_is(m, quoted, wanted));
        match index {
            Some(_) => Ok((path, Some((quoted, wanted.to_owned())))),
            None => Err(Declined::at(
                line,
                format!("`{}` has no member `{wanted}`", element.trim()),
            )),
        }
    }

    pub(super) fn open_last(&mut self, line: usize) -> Result<(), Declined> {
        let Some(path) = self.last.clone() else {
            return Err(Declined::at(line, "there is no declaration for this `{`"));
        };
        let shape = self.node(&path).shape;
        match open_of(shape) {
            Open::None => Err(Declined::at(
                line,
                format!("a {} has no body", shape_word(shape)),
            )),
            Open::Members => {
                self.members = Some((path, line));
                self.slot = Slot::Attribute;
                Ok(())
            }
            Open::Group => {
                if self.open.len() >= MAX_DEPTH {
                    return Err(Declined::at(line, "packages nest too deep"));
                }
                self.node_mut(&path).composite = true;
                self.open.push((path, line));
                Ok(())
            }
        }
    }

    pub(super) fn close(&mut self, line: usize) -> Result<(), Declined> {
        if self.open.pop().is_none() {
            return Err(Declined::at(line, "there is no `{` for this `}`"));
        }
        Ok(())
    }
}
