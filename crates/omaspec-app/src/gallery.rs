//! The examples that come with Omaspec: the editor's gallery
//! (Ctrl+Shift+E) shows them as tiles, `omaspec example` prints them.
//! Their source is `examples/gallery`, where CI lints and draws them.

use std::borrow::Cow;
use std::path::Path;
use std::sync::LazyLock;

use omaspec_core::Language;

/// What an example is about, for the gallery's filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// State machines, scenarios, activities, flows, timing, signal flow.
    Behavior,
    /// Classes, deployments, use cases, entities.
    Structure,
    /// Mind maps, work breakdowns, schedules.
    Plans,
    /// JSON and charts.
    Data,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Behavior, Group::Structure, Group::Plans, Group::Data];

    pub fn name(self) -> &'static str {
        match self {
            Group::Behavior => "behavior",
            Group::Structure => "structure",
            Group::Plans => "plans",
            Group::Data => "data",
        }
    }
}

pub struct Example {
    /// The file name it is saved under, which the tab takes.
    pub file: &'static str,
    pub title: &'static str,
    /// What it shows, in a few words.
    pub about: &'static str,
    pub group: Group,
    /// A larger one, that shows what the engines do with much at once.
    pub complex: bool,
    pub text: &'static str,
}

impl Example {
    pub fn language(&self) -> Language {
        Language::from_file_name(self.file).unwrap_or(Language::PlantUml)
    }

    /// The file name without its extension.
    pub fn stem(&self) -> &'static str {
        Path::new(self.file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(self.file)
    }

    /// Whether every word of `query` is in its title, file name, kind,
    /// group, language or description, or is `complex` for a complex one,
    /// ignoring case.
    pub fn matches(&self, query: &str) -> bool {
        let hay = match EXAMPLES.iter().position(|e| e.file == self.file) {
            Some(at) => Cow::Borrowed(HAYSTACKS[at].as_str()),
            None => Cow::Owned(self.haystack()),
        };
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| hay.contains(word))
    }
}

impl Example {
    /// The words a search looks in, in lower case.
    fn haystack(&self) -> String {
        let kind = omaspec_core::classify(self.text, self.language());
        format!(
            "{} {} {} {} {} {} {}",
            self.title,
            self.file,
            crate::icons::label(&kind),
            self.group.name(),
            self.language().name(),
            self.about,
            if self.complex { "complex" } else { "" }
        )
        .to_lowercase()
    }
}

/// Each example's [`Example::haystack`], made once: the gallery searches
/// them every frame.
static HAYSTACKS: LazyLock<Vec<String>> =
    LazyLock::new(|| EXAMPLES.iter().map(Example::haystack).collect());

macro_rules! example {
    ($file:literal, $group:ident, $title:literal, $about:literal) => {
        example!($file, $group, $title, $about, false)
    };
    ($file:literal, $group:ident, $title:literal, $about:literal, $complex:literal) => {
        Example {
            file: $file,
            title: $title,
            about: $about,
            group: Group::$group,
            complex: $complex,
            text: include_str!(concat!("../../../examples/gallery/", $file)),
        }
    };
}

/// Every example, in the gallery's order: by group, the complex ones
/// after the others.
pub static EXAMPLES: &[Example] = &[
    example!(
        "coffee-machine.puml",
        Behavior,
        "A coffee machine",
        "Nested states, guards and a refill."
    ),
    example!(
        "parcel.puml",
        Behavior,
        "A parcel",
        "Its way from the order to the door, and a choice at the doorstep."
    ),
    example!(
        "crossing.mmd",
        Behavior,
        "A pedestrian crossing",
        "A Mermaid state machine with a nested state."
    ),
    example!(
        "pizza.puml",
        Behavior,
        "Pizza night",
        "A scenario with a loop and two endings."
    ),
    example!(
        "agents.puml",
        Behavior,
        "Agents at work",
        "A workflow of agents with two places a person decides: follow a run as it is written with preview --follow."
    ),
    example!(
        "agent.puml",
        Behavior,
        "An agent's life cycle",
        "One agent on a task, waiting for a person before it changes something; the tool call is checked against it."
    ),
    example!(
        "tool-call.mmd",
        Behavior,
        "A tool call",
        "A scenario in Mermaid held against the agent's life cycle in PlantUML: each message the agent gets is an event there."
    ),
    example!(
        "tea.puml",
        Behavior,
        "Tea, the old way",
        "An activity in PlantUML's old syntax: a choice, a bar and a note."
    ),
    example!(
        "repair-shop.mmd",
        Behavior,
        "A bike repair shop",
        "Mermaid swimlanes: a lane for each who does a step."
    ),
    example!(
        "pull-request.mmd",
        Behavior,
        "A pull request",
        "A Mermaid sequence: review until approved."
    ),
    example!(
        "first-day.puml",
        Behavior,
        "A first day at work",
        "Swimlanes, a fork and a decision."
    ),
    example!(
        "friday.mmd",
        Behavior,
        "Deploy on a Friday?",
        "A Mermaid flowchart that decides."
    ),
    example!(
        "washing-machine.puml",
        Behavior,
        "A washing machine",
        "Timing: a program, a lock, the drum's speed."
    ),
    example!(
        "ev-charging.puml",
        Behavior,
        "EV fast charging",
        "Playable timing: concise hexagons, robust states, clock, analog curve and highlight.",
        true
    ),
    example!(
        "search-box.mmd",
        Behavior,
        "A search box",
        "A Mermaid marble diagram: keys debounced, a search in flight cancelled by the next."
    ),
    example!(
        "thermostat.puml",
        Behavior,
        "A room thermostat",
        "Signal flow between blocks and their ports."
    ),
    example!(
        "elevator.puml",
        Behavior,
        "An elevator",
        "Regions, a choice, an emergency and its way out.",
        true
    ),
    example!(
        "media-player.mmd",
        Behavior,
        "A media player",
        "Mermaid: nested states beside a second region.",
        true
    ),
    example!(
        "checkout.puml",
        Behavior,
        "Checking out",
        "Boxes, alt, loop with break, par, opt, numbering.",
        true
    ),
    example!(
        "incident.puml",
        Behavior,
        "Handling an incident",
        "Three lanes, branches, a fork and a retry loop.",
        true
    ),
    example!(
        "pipeline.mmd",
        Behavior,
        "A delivery pipeline",
        "A Mermaid flowchart in three subgraphs.",
        true
    ),
    example!(
        "bookshop.puml",
        Structure,
        "A bookshop",
        "Classes, an interface, an enum, multiplicities."
    ),
    example!(
        "smart-home.puml",
        Structure,
        "A smart home",
        "Devices, a hub and what talks to what."
    ),
    example!(
        "ticket-machine.puml",
        Structure,
        "A ticket machine",
        "Use cases, two actors and what they include."
    ),
    example!(
        "recipes.mmd",
        Structure,
        "Recipes",
        "A Mermaid entity relationship diagram."
    ),
    example!(
        "brakes.mmd",
        Structure,
        "What the brakes have to do",
        "A Mermaid requirement diagram: what satisfies and verifies what."
    ),
    example!(
        "bike-rental.puml",
        Structure,
        "A bike rental",
        "C4-PlantUML: people, containers, a boundary and a legend."
    ),
    example!(
        "checkout-zen.mmd",
        Behavior,
        "Paying for an order, in ZenUML",
        "ZenUML: a sequence written as code, drawn by the sequence engine."
    ),
    example!(
        "downloads.mmd",
        Data,
        "Downloads in the first half year",
        "A Mermaid XY chart: bars and a line over the months."
    ),
    example!(
        "energy-flow.mmd",
        Data,
        "Where the energy goes",
        "A Mermaid sankey: each flow as wide as what it carries."
    ),
    example!(
        "priorities.mmd",
        Data,
        "What to build next",
        "A Mermaid quadrant chart: each idea by its effort and its value."
    ),
    example!(
        "budget.mmd",
        Data,
        "Where the budget goes",
        "A Mermaid treemap: each box as large as its share."
    ),
    example!(
        "team-skills.mmd",
        Data,
        "What the team can do",
        "A Mermaid radar: an axis for each skill, a shape for each person."
    ),
    example!(
        "tcp-header.mmd",
        Data,
        "A TCP header",
        "A Mermaid packet: a field over its bits, 32 to a row."
    ),
    example!(
        "bakery.puml",
        Data,
        "A bakery's year",
        "A PlantUML chart: bars stacked by what sold, the margin on a second axis."
    ),
    example!(
        "solar-output.puml",
        Data,
        "Rooftop solar, by season",
        "A PlantUML chart over ISO dates: bulleted line and scatter series with multi-line Creole annotations."
    ),
    example!(
        "json-grammar.puml",
        Data,
        "JSON, rule by rule",
        "EBNF as railroads: a track for each rule, its choices and repetitions."
    ),
    example!(
        "date-regex.puml",
        Data,
        "A date, as ISO writes it",
        "A regular expression as a railroad: groups, classes and counts."
    ),
    example!(
        "release-ditaa.puml",
        Structure,
        "A release, drawn in characters",
        "Ditaa: boxes, lines and arrows typed as text, with colors and shapes."
    ),
    example!(
        "sign-up.puml",
        Structure,
        "A sign-up form",
        "Salt: a wireframe of fields, check boxes, tabs, a menu and a tree."
    ),
    example!(
        "insurance.puml",
        Structure,
        "Handling a claim",
        "ArchiMate: business, application and technology, each with its icon."
    ),
    example!(
        "home-network.puml",
        Structure,
        "A home network",
        "A network diagram (nwdiag): two networks, the servers on them, their addresses."
    ),
    example!(
        "agent-platform.puml",
        Structure,
        "An AI agent platform",
        "An architecture by hand: boxes with lists, emoji, colors by layer.",
        true
    ),
    example!(
        "library.puml",
        Structure,
        "A library system",
        "Three packages, inheritance, composition, roles.",
        true
    ),
    example!(
        "service-mesh.mmd",
        Structure,
        "A radial service hub",
        "Mermaid radial layout (elk.radial): rings around a gateway with clustered subgraphs.",
        true
    ),
    example!(
        "garden.puml",
        Plans,
        "A garden year",
        "A mind map, branching both ways."
    ),
    example!(
        "moving-house.puml",
        Plans,
        "Moving house",
        "A work breakdown in three phases."
    ),
    example!(
        "city-library.puml",
        Plans,
        "What a city library can do",
        "A capability map: areas, what is in them, and how mature each is."
    ),
    example!(
        "online-course.puml",
        Plans,
        "An online course",
        "A story map: what learners do, and what goes into each release."
    ),
    example!(
        "treehouse.puml",
        Plans,
        "Building a treehouse",
        "A Gantt chart: tasks, order, a milestone."
    ),
    example!(
        "app-launch.puml",
        Plans,
        "Launching an app",
        "Three phases, overlaps, progress, milestones.",
        true
    ),
    example!(
        "release-train.mmd",
        Plans,
        "A release train",
        "A Mermaid git graph: branches, merges, a cherry-picked hotfix and release tags."
    ),
    example!(
        "sprint-board.mmd",
        Plans,
        "A sprint board",
        "A Mermaid kanban board: columns, assignees, tickets and priorities."
    ),
    example!(
        "local-first-timeline.mmd",
        Plans,
        "Milestones of local-first tools",
        "A Mermaid timeline: sections, periods and milestones."
    ),
    example!(
        "settings.puml",
        Data,
        "Editor settings",
        "JSON as a tree of cards, each value in its row."
    ),
    example!(
        "recipe.puml",
        Data,
        "Pancakes",
        "YAML as a tree of cards, one row lit."
    ),
    example!("day.mmd", Data, "Where a day goes", "A Mermaid pie chart."),
];

/// The example named `name`, with or without its extension.
pub fn find(name: &str) -> Option<&'static Example> {
    EXAMPLES.iter().find(|e| e.file == name || e.stem() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_example_is_found_by_its_name_and_names_are_unique() {
        let mut stems: Vec<&str> = EXAMPLES.iter().map(Example::stem).collect();
        stems.sort_unstable();
        stems.dedup();
        assert_eq!(stems.len(), EXAMPLES.len());
        for example in EXAMPLES {
            assert_eq!(find(example.stem()).unwrap().file, example.file);
            assert_eq!(find(example.file).unwrap().file, example.file);
            assert_eq!(
                omaspec_core::detect(example.text, None),
                example.language(),
                "{}",
                example.file
            );
        }
        assert!(find("nothing").is_none());
    }

    #[test]
    fn every_word_of_a_query_has_to_match() {
        let coffee = find("coffee-machine").unwrap();
        assert!(coffee.matches("Coffee"));
        assert!(!coffee.matches("complex"));
        assert!(find("elevator").unwrap().matches("complex state"));
        assert!(find("pizza").unwrap().matches("sequence"));
        assert!(coffee.matches("plantuml behavior"));
        assert!(!coffee.matches("coffee mermaid"));
        assert!(coffee.matches(""));
    }
}
