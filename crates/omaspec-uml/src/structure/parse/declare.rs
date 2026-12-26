//! Element declaration, merging, JSON/map blocks, and namespace insertion.

use super::*;

impl Parser {
    pub(super) fn declare(&mut self, mut decl: Decl) -> Result<(), Declined> {
        // `cloud {`: a box of no name holds others in a description
        // diagram, each such box another; no line names it.
        if decl.key.is_empty() {
            if self.classes {
                return Err(Declined::at(
                    decl.line,
                    "a package without a name in a class diagram is not supported yet",
                ));
            }
            self.unnamed += 1;
            decl.key = format!("{UNNAMED}{}", self.unnamed);
        }
        // `#header:`: a class's name band. On another box PlantUML errors in
        // a class diagram (`No such color`, under `allowmixing`) and
        // ignores it in a description diagram.
        let classy = matches!(
            decl.shape,
            Shape::Class
                | Shape::Abstract
                | Shape::Interface
                | Shape::Enum
                | Shape::Entity
                | Shape::Annotation
                | Shape::Object
                | Shape::Package
                | Shape::Folder
                | Shape::Lollipop
                | Shape::Diamond
                | Shape::Point
        );
        if decl.more.header.is_some() && !classy {
            if self.classes {
                return Err(Declined::at(
                    decl.line,
                    "`header:` on this kind of box is not supported yet",
                ));
            }
            decl.more.header = None;
        }
        // An association's diamond is a class diagram's, and takes no
        // color: PlantUML draws it in its own style only.
        if decl.shape == Shape::Diamond {
            if !self.classes {
                return Err(Declined::refused(
                    decl.line,
                    "a diamond is a class diagram's (`allowmixing` to mix them)",
                ));
            }
            decl.fill = None;
            decl.line_color = None;
            decl.more = More::default();
        }
        // `<> D` where a `D` stands anywhere, or a line named one:
        // PlantUML refuses it.
        // A `D` by its key: a label or a note's words are no box of it.
        if decl.global
            && (self.find_by(&decl.key, Lookup::Key).is_some()
                || self
                    .pending
                    .iter()
                    .any(|item| item.from.key == decl.key || item.to.key == decl.key))
        {
            return Err(Declined::refused(
                decl.line,
                format!("`{}` exists already", decl.key),
            ));
        }
        // A circle or a diamond of a name a line before it named:
        // PlantUML refuses it ([`Self::merge`] where the line made it); a
        // line of another package names another, where names belong to
        // their packages.
        let (namespaced, here) = (self.namespaced(), self.here());
        let named = |raw: &RawName, home: &[usize]| {
            raw.key == decl.key && (!namespaced || home == here.as_slice())
        };
        if matches!(decl.shape, Shape::Diamond | Shape::Lollipop)
            && self
                .pending
                .iter()
                .any(|item| named(&item.from, &item.home) || named(&item.to, &item.home))
        {
            return Err(Declined::refused(
                decl.line,
                format!("`{}` is named by a line already", decl.key),
            ));
        }
        let here = self.here();
        let place = self.place();
        let shown_before = decl.label.clone();
        let mut short_declared: Option<(Vec<usize>, String)> = None;
        let path =
            if let Some((home, last)) = self.qualified(&decl.key, decl.shape, &here, decl.line)? {
                // `class a.b.C`: in the packages its name gives, called by
                // its last part.
                decl.label = short_label(&decl.label, &decl.key, &last);
                if last != decl.key {
                    short_declared = Some((home.clone(), last.clone()));
                }
                match self.child(&home, &decl.key, &last) {
                    Some(path) => {
                        self.merge(&path, &decl)?;
                        path
                    }
                    None => {
                        let label = decl.label.clone();
                        self.insert_at(&decl, &home, &label)?
                    }
                }
            } else if let Some(path) = if self.namespaced()
                && (SpotKind::of_shape(decl.shape).is_some()
                    || decl.open == Open::Group
                    || matches!(
                        decl.shape,
                        Shape::Package | Shape::Lollipop | Shape::Diamond
                    )) {
                // A class and its kin, a circle and a diamond, and a
                // package or any box that holds others, belong to the
                // package they are declared in.
                self.find_near(&decl.key, Lookup::Declared, &here)
            } else {
                self.find_by(&decl.key, Lookup::Declared)
            } {
                self.merge(&path, &decl)?;
                path
            } else {
                self.insert(&decl)?
            };
        if !decl.key.starts_with(UNNAMED) {
            self.mentions
                .push(crate::Mention::declared(&decl.key, &shown_before, decl.line).within(&place));
            if let Some((home, last)) = short_declared {
                let home_place = self.place_of(&home);
                self.mentions.push(
                    crate::Mention::declared(&last, &decl.label, decl.line).within(&home_place),
                );
            }
        }
        for parent in &decl.parents {
            if !parent.raw.key.starts_with(UNNAMED) {
                self.mentions
                    .push(crate::Mention::used(&parent.raw.key, decl.line).within(&place));
            }
        }
        match decl.open {
            Open::Members => {
                if self.open.len() + 1 > MAX_DEPTH {
                    return Err(Declined::at(decl.line, "declarations nest too deep"));
                }
                self.members = Some((path.clone(), decl.line));
                self.slot = Slot::Attribute;
            }
            Open::Group => {
                if self.open.len() >= MAX_DEPTH {
                    return Err(Declined::at(decl.line, "packages nest too deep"));
                }
                self.node_mut(&path).composite = true;
                self.open.push((path.clone(), decl.line));
            }
            Open::None => {}
        }
        // A box declared right in `together` joins its rank.
        let depth = self.open.len() - usize::from(decl.open == Open::Group);
        if let Some((members, _, at)) = self.together.last_mut()
            && *at == depth
            && !members.iter().any(|m| m.key == decl.key)
        {
            members.push(RawName {
                key: decl.key.clone(),
                label: decl.label.clone(),
                shape: None,
                quoted: false,
                business: false,
            });
        }
        let home = self.here();
        for parent in &decl.parents {
            // Where names belong to their packages, a parent is made in
            // the declaration's package as it is read, as PlantUML makes
            // it; a later line finds it.
            let found = if self.near(parent.raw.shape) && parent.raw.pair().is_none() {
                let made = match self.find_near(&parent.raw.key, Lookup::Key, &home) {
                    Some(at) => at,
                    None => self.ensure(&parent.raw, &home, decl.line, true)?,
                };
                [Some(made), Some(path.clone())]
            } else {
                [None, None]
            };
            self.pending.push(Pending {
                qualifiers: [None, None],
                own: None,
                members: [None, None],
                style: Default::default(),
                from: parent.raw.clone_name(),
                to: RawName {
                    key: decl.key.clone(),
                    label: decl.label.clone(),
                    shape: None,
                    quoted: false,
                    business: false,
                },
                from_card: None,
                to_card: None,
                from_head: Head::Triangle,
                to_head: Head::None,
                dash: parent.dash,
                bold: false,
                hidden: false,
                toward: None,
                color: None,
                label: None,
                line: decl.line,
                home: home.clone(),
                strict: [true, false],
                found,
                note: None,
            });
        }
        let key = self.node(&path).key.clone();
        self.named.insert(key.clone());
        self.recent = Recent::Element(key, Some(path.clone()));
        self.last = Some(path);
        Ok(())
    }

    /// A name first named by a line or a member line is made then, as
    /// PlantUML makes it: a note without `of` after it is on it, and on an
    /// association's point after its pair.
    pub(super) fn named_by_line(&mut self, raw: &RawName, at: Option<&Vec<usize>>) {
        if raw.pair().is_some() {
            self.recent = Recent::Point;
        } else if self.named.insert(raw.key.clone()) {
            self.recent = Recent::Element(raw.key.clone(), at.cloned());
        }
    }

    /// `json name { … }`: data among the boxes, its value from the opening
    /// brace to the one that closes it, which the drawer draws as a table
    /// under its name, as PlantUML draws it.
    pub(super) fn json(
        &mut self,
        lines: &[Line],
        at: usize,
        rest: &str,
    ) -> Result<usize, Declined> {
        let no = lines[at].no;
        let Some(name) = rest.trim().strip_suffix('{').map(str::trim) else {
            return Err(Declined::at(
                no,
                "a `json` element is written `json name {`",
            ));
        };
        if name.is_empty() || name.contains(char::is_whitespace) || name.contains('"') {
            return Err(Declined::at(no, "a `json` element needs one name"));
        }
        // Words of letters, digits and `_`, parted by dots (`a.b`), into
        // packages as PlantUML parts them; or a name of no dot, whole
        // (`J-K`, `$J`, `a::b`), as it takes one. Not what PlantUML errors
        // on (`J<T>`, `<<J>>`), nor a dot it might part otherwise (`.J`).
        let worded = name
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_'))
            || (!name.contains(['.', '<', '>', '{', '}', '[', ']']) && !name.starts_with('#'));
        // Nor a name under a box that holds nothing (`json J.K` after
        // `class J`).
        let under_a_box = name.split_once('.').is_some_and(|(first, _)| {
            self.find_by(first, Lookup::Key)
                .is_some_and(|path| !self.node(&path).composite)
        });
        // A name the separator set parts into packages (`a::b` under
        // `set separator ::`), as PlantUML parts it: left to it.
        let parted = self
            .separator
            .as_deref()
            .is_some_and(|sep| sep != "." && name.contains(sep));
        if !worded || under_a_box || parted {
            return Err(Declined::at(
                no,
                format!("`{name}` as the name of a `json` element is not supported yet"),
            ));
        }
        let named = self
            .pending
            .iter()
            .any(|item| item.from.key == name || item.to.key == name);
        if self.find_by(name, Lookup::Key).is_some() || named {
            return Err(Declined::at(no, format!("`{name}` is declared already")));
        }
        let mut value = String::from("{");
        let mut depth = 1usize;
        let mut next = at + 1;
        while depth > 0 {
            let Some(line) = lines.get(next) else {
                return Err(Declined::at(
                    no,
                    "the `json` element has no `}` that closes it",
                ));
            };
            depth = braces(line.text, depth);
            // Its last `}` stands alone on its line, as PlantUML ends it.
            if depth == 0 && line.text.trim() != "}" {
                return Err(Declined::at(
                    line.no,
                    "a `json` element that does not end with `}` alone on its line is not supported yet",
                ));
            }
            value.push('\n');
            value.push_str(line.text);
            next += 1;
        }
        // Declared as a class is, so a dotted name parts into its packages
        // in a class diagram, as PlantUML parts it; then a box of data.
        let before = self.root.counts().0;
        self.declare(Decl {
            key: name.to_owned(),
            // Its name as written: a `~` is no escape there.
            label: name.replace('~', "~~"),
            shape: Shape::Class,
            stereotypes: Vec::new(),
            spot: None,
            spotted: false,
            fill: None,
            line_color: None,
            more: More::default(),
            open: Open::None,
            parents: Vec::new(),
            link: None,
            visibility: None,
            global: false,
            business: false,
            line: no,
        })?;
        // A box that stood already took the declaration (a class of that
        // label, where names are the diagram's): PlantUML draws the two.
        if self.root.counts().0 == before {
            return Err(Declined::at(no, format!("`{name}` is declared already")));
        }
        if let Some(path) = self.last.clone() {
            let node = self.node_mut(&path);
            node.shape = Shape::Rectangle;
            node.spot = None;
            node.data = Some(value);
        }
        Ok(next)
    }

    pub(super) fn merge(&mut self, path: &[usize], decl: &Decl) -> Result<(), Declined> {
        let node = self.node_mut(path);
        // Declared again, a box with words in brackets shows its name in
        // PlantUML: left to it.
        if node.described {
            return Err(Declined::at(
                decl.line,
                format!(
                    "`{}` declared again after its words in brackets is not supported yet",
                    decl.key
                ),
            ));
        }
        // The last declaration says the class's mark, or that it has
        // none (`class Alpha` after `-class Alpha`), as PlantUML reads it.
        node.visibility = decl.visibility;
        // A circle or a diamond of a name a line made: PlantUML refuses
        // it.
        if !node.explicit && matches!(decl.shape, Shape::Diamond | Shape::Lollipop) {
            return Err(Declined::refused(
                decl.line,
                format!("`{}` is already a {}", decl.key, shape_word(node.shape)),
            ));
        }
        // `class a` beside the package `a.B` made: PlantUML refuses it too.
        if !node.explicit
            && node.composite
            && node.shape == Shape::Package
            && decl.shape != Shape::Package
        {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is a package already", decl.key),
            ));
        }
        if node.explicit && node.shape != decl.shape && !compatible(node.shape, decl.shape) {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is already a {}", decl.key, shape_word(node.shape)),
            ));
        }
        // `()` is a component diagram's: the interface is its circle.
        if !node.explicit || matches!(decl.shape, Shape::Abstract | Shape::Lollipop) {
            node.shape = decl.shape;
        }
        node.business |= decl.business;
        node.explicit = true;
        if decl.label != decl.key || node.label.value == node.key {
            node.label = text_at(&decl.label, decl.line);
        }
        for stereotype in &decl.stereotypes {
            node.stereotypes.push(text_at(stereotype, decl.line));
        }
        // A box declared again keeps the circle a stereotype wrote it,
        // as another kind too, until a stereotype is written again, and
        // its kind's while its kind stays, as in PlantUML.
        let wanted = decl
            .spot
            .clone()
            .or_else(|| SpotKind::of_shape(node.shape).map(Spot::of));
        let keeps = !decl.spotted
            && decl.stereotypes.is_empty()
            && node.spot.as_ref().is_some_and(|have| {
                have.own || wanted.as_ref().is_some_and(|want| have.kind == want.kind)
            });
        if !keeps {
            node.spot = wanted;
        }
        if let Some(fill) = &decl.fill {
            node.fill = Some(fill.clone());
        }
        if let Some(color) = &decl.line_color {
            node.line_color = Some(color.clone());
        }
        decl.more.lay(node);
        if decl.link.is_some() {
            node.link.clone_from(&decl.link);
        }
        Ok(())
    }

    pub(super) fn insert(&mut self, decl: &Decl) -> Result<Vec<usize>, Declined> {
        let here = self.here();
        self.insert_at(decl, &here, &decl.label)
    }

    /// The packages a name written with the separator (`a.b.C`) stands
    /// in, from `home`, made where they are missing, and the name's last
    /// part; `None` where the name has no separator, or is no class's,
    /// object's or package's, which are the ones PlantUML parts.
    pub(super) fn qualified(
        &mut self,
        key: &str,
        shape: Shape,
        home: &[usize],
        line: usize,
    ) -> Result<Option<(Vec<usize>, String)>, Declined> {
        let Some(sep) = self.separator.clone().filter(|_| self.classes) else {
            return Ok(None);
        };
        let parted = matches!(
            shape,
            Shape::Class
                | Shape::Abstract
                | Shape::Interface
                | Shape::Enum
                | Shape::Entity
                | Shape::Annotation
                | Shape::Object
                | Shape::Package
        ) || (shape == Shape::Lollipop && key.contains("()"));
        // `.Base` names a box at the top, `.a.B` one in the top's `a`.
        let (key, from_top) = match key.strip_prefix(sep.as_str()) {
            Some(rest) => (rest, true),
            None => (key, false),
        };
        let parts: Vec<&str> = key.split(sep.as_str()).collect();
        if !parted || parts.iter().any(|part| part.trim().is_empty()) {
            return Ok(None);
        }
        if parts.len() < 2 {
            return Ok(from_top.then(|| (Vec::new(), parts[0].to_owned())));
        }
        let (packages, last) = parts.split_at(parts.len() - 1);
        let packages: Vec<String> = packages.iter().map(|p| (*p).to_owned()).collect();
        // From the top where its first package stands there (`net.dummy.P`
        // inside `namespace net.foo`), else from where it is written.
        let at_top = from_top
            || self.root.nodes.iter().any(|node| {
                node.composite && (node.key == packages[0] || node.label.value == packages[0])
            });
        let mut path = if at_top { Vec::new() } else { home.to_vec() };
        let mut prefix = String::new();
        for part in packages {
            prefix = if prefix.is_empty() {
                part.clone()
            } else {
                format!("{prefix}{sep}{part}")
            };
            let found = self.container(&path).nodes.iter().position(|node| {
                node.composite && (node.key == prefix || node.label.value == part)
            });
            let index = match found {
                Some(index) => index,
                None => {
                    if path.len() >= MAX_DEPTH {
                        return Err(Declined::at(line, "packages nest too deep"));
                    }
                    let index = self.container(&path).nodes.len();
                    self.container_mut(&path).nodes.push(Element {
                        key: prefix.clone(),
                        label: text_at(&part, line),
                        stereotypes: Vec::new(),
                        members: Vec::new(),
                        shape: Shape::Package,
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
                        business: false,
                        explicit: false,
                        composite: true,
                        children: Group::default(),
                        link: None,
                        hidden: false,
                        spot: None,
                        line,
                    });
                    index
                }
            };
            path.push(index);
        }
        Ok(Some((path, last[0].to_owned())))
    }

    /// The box a whole name (`a.b.C`) names through the packages it
    /// stands in, by their labels from the top; none is made.
    pub(super) fn through_packages(&self, name: &str) -> Option<Vec<usize>> {
        self.through_from(&[], name)
    }

    /// The box a whole name (`a.b.C`) names through the packages from the
    /// one at `home`: each part a package there by its name, the last the
    /// box.
    pub(super) fn through_from(&self, home: &[usize], name: &str) -> Option<Vec<usize>> {
        let sep = self.separator.as_deref().filter(|_| self.classes)?;
        let parts: Vec<&str> = name.split(sep).collect();
        if parts.len() < 2 {
            return None;
        }
        let mut path = home.to_vec();
        for (at, part) in parts.iter().enumerate() {
            let last = at + 1 == parts.len();
            let index = self.container(&path).nodes.iter().position(|node| {
                (last || node.composite) && (node.label.value == *part || node.key == *part)
            })?;
            path.push(index);
        }
        Some(path)
    }

    /// The element of the package at `home` a qualified name names: by
    /// that name, or by its last part.
    pub(super) fn child(&self, home: &[usize], key: &str, label: &str) -> Option<Vec<usize>> {
        let index = self
            .container(home)
            .nodes
            .iter()
            .position(|node| node.key == key || node.key == label)?;
        let mut path = home.to_vec();
        path.push(index);
        Some(path)
    }

    pub(super) fn insert_at(
        &mut self,
        decl: &Decl,
        here: &[usize],
        label: &str,
    ) -> Result<Vec<usize>, Declined> {
        let here = here.to_vec();
        let stereotypes: Vec<Text> = decl
            .stereotypes
            .iter()
            .map(|s| text_at(s, decl.line))
            .collect();
        let spot = decl
            .spot
            .clone()
            .or_else(|| SpotKind::of_shape(decl.shape).map(Spot::of));
        let index = self.container(&here).nodes.len();
        self.container_mut(&here).nodes.push(Element {
            key: decl.key.clone(),
            label: text_at(label, decl.line),
            stereotypes,
            members: Vec::new(),
            shape: decl.shape,
            fill: decl.fill.clone(),
            line_color: decl.line_color.clone(),
            thickness: decl.more.thickness,
            text_color: decl.more.text.clone(),
            border_dash: decl.more.dash,
            header: decl.more.header.clone(),
            data: None,
            described: false,
            explicit: true,
            composite: matches!(decl.open, Open::Group),
            children: Group::default(),
            link: decl.link.clone(),
            hidden: false,
            spot,
            visibility: decl.visibility,
            hidden_stereotypes: Vec::new(),
            business: decl.business,
            line: decl.line,
        });
        let mut path = here;
        path.push(index);
        Ok(path)
    }
}
