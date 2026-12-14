use crate::engine::BranchMetadata;
use crate::git::{GitRepo, refs};
use anyhow::Result;
use std::collections::{HashMap, HashSet};

/// Represents a branch in the stack
#[derive(Debug, Clone)]
pub struct StackBranch {
    pub name: String,
    pub parent: Option<String>,
    /// Stored SHA of the parent at the time this branch was last rebased.
    /// `None` for trunk (which has no parent).
    pub parent_revision: Option<String>,
    pub children: Vec<String>,
    pub needs_restack: bool,
    pub pr_number: Option<u64>,
    pub pr_state: Option<String>,
    pub pr_is_draft: Option<bool>,
}

/// The full stack structure
#[derive(Debug, Clone)]
pub struct Stack {
    pub branches: HashMap<String, StackBranch>,
    pub trunk: String,
}

impl Stack {
    /// Load the stack from git metadata
    pub fn load(repo: &GitRepo) -> Result<Self> {
        Self::load_inner(repo, true, None, None)
    }

    pub(crate) fn topology(repo: &GitRepo) -> Result<Self> {
        Self::load_inner(repo, false, None, None)
    }

    pub(crate) fn load_with_facts(repo: &GitRepo) -> Result<(Self, TrackedFacts)> {
        let mut facts = TrackedFacts::default();
        let stack = Self::load_inner(repo, true, Some(&mut facts), None)?;
        Ok((stack, facts))
    }

    pub(crate) fn refresh(
        repo: &GitRepo,
        cache: &mut HashMap<git2::Oid, BranchMetadata>,
    ) -> Result<Self> {
        Self::load_inner(repo, true, None, Some(cache))
    }

    fn load_inner(
        repo: &GitRepo,
        check_restack: bool,
        mut facts: Option<&mut TrackedFacts>,
        mut cache: Option<&mut HashMap<git2::Oid, BranchMetadata>>,
    ) -> Result<Self> {
        let trunk = repo.trunk_branch()?;
        let git = repo.inner();
        let mut branches: HashMap<String, StackBranch> = HashMap::new();
        let mut tips = HashMap::new();
        let mut live = HashSet::new();
        // The ref iterator already has the blob OID. Don't reopen each metadata ref.
        for reference in git.references_glob(&format!("{}*", refs::METADATA_REF_PREFIX))? {
            let reference = reference?;
            let Ok(name) = reference.name() else { continue };
            let Some(branch_name) = name
                .strip_prefix(refs::METADATA_REF_PREFIX)
                .map(str::to_owned)
            else {
                continue;
            };
            let Ok(branch) = git.find_branch(&branch_name, git2::BranchType::Local) else {
                continue;
            };
            let oid = reference
                .target()
                .ok_or_else(|| anyhow::anyhow!("Reference has no target"))?;
            let raw = if let Some(meta) = cache.as_ref().and_then(|c| c.get(&oid)) {
                meta.clone()
            } else {
                let meta: BranchMetadata = serde_json::from_slice(git.find_blob(oid)?.content())?;
                if let Some(cache) = cache.as_mut() {
                    cache.insert(oid, meta.clone());
                }
                meta
            };
            if cache.is_some() {
                live.insert(oid);
            }
            let meta = BranchMetadata::normalize(raw, git)?;
            let tip = check_restack
                .then(|| branch.get().peel_to_commit().ok())
                .flatten();
            if let Some(tip) = &tip {
                tips.insert(branch_name.clone(), Some(tip.id()));
            }
            let parent = if check_restack {
                *tips
                    .entry(meta.parent_branch_name.clone())
                    .or_insert_with(|| {
                        git.find_branch(&meta.parent_branch_name, git2::BranchType::Local)
                            .ok()
                            .and_then(|b| b.get().peel_to_commit().ok())
                            .map(|c| c.id())
                    })
            } else {
                None
            };
            let needs_restack =
                parent.is_some_and(|base| meta.needs_restack_at(git, tip.as_ref(), base));
            if let Some(facts) = facts.as_mut()
                && branch_name != trunk
            {
                if meta.frozen {
                    facts.frozen.insert(branch_name.clone());
                }
                if meta.source_remote.is_some() {
                    facts.imported.insert(branch_name.clone());
                }
                let name = meta.parent_branch_name.trim();
                if !name.is_empty()
                    && name != trunk
                    // Reuse the resolved parent unless trimming changed the name.
                    && (name != meta.parent_branch_name || parent.is_none())
                    && repo.branch_commit(name).is_err()
                {
                    facts
                        .missing_parent
                        .insert(branch_name.clone(), name.to_string());
                }
            }
            branches.insert(
                branch_name.clone(),
                StackBranch {
                    name: branch_name.clone(),
                    parent: Some(meta.parent_branch_name.clone()),
                    parent_revision: Some(meta.parent_branch_revision.clone()),
                    children: Vec::new(),
                    needs_restack,
                    pr_number: meta.pr_info.as_ref().map(|p| p.number),
                    pr_state: meta.pr_info.as_ref().map(|p| p.state.clone()),
                    pr_is_draft: meta.pr_info.as_ref().and_then(|p| p.is_draft),
                },
            );
        }
        if let Some(cache) = cache {
            cache.retain(|id, _| live.contains(id));
        }

        // Second pass: populate children and find orphans
        let branch_names: Vec<String> = branches.keys().cloned().collect();
        let mut orphaned_branches: Vec<String> = Vec::new();

        for name in branch_names {
            if let Some(parent_name) = branches.get(&name).and_then(|b| b.parent.clone()) {
                if parent_name == trunk {
                    // Direct child of trunk - will be handled below
                    continue;
                }
                if let Some(parent) = branches.get_mut(&parent_name) {
                    parent.children.push(name.clone());
                } else {
                    // Parent doesn't exist - this branch is orphaned.
                    // Treat it as a direct child of trunk and mark it for restack so
                    // the restack loop will rebase it onto trunk.  We preserve
                    // parent_revision (the deleted branch's tip SHA) so that
                    // `git rebase --onto trunk <old_parent_sha> branch` replays only
                    // the branch's own commits and not the deleted parent's commits.
                    orphaned_branches.push(name.clone());
                }
            }
        }

        // Reparent orphaned branches to trunk in-memory so the restack loop
        // picks them up with the correct parent.
        for name in &orphaned_branches {
            if let Some(br) = branches.get_mut(name) {
                br.parent = Some(trunk.clone());
                br.needs_restack = true;
            }
        }

        // Collect direct children of trunk, including orphaned branches that
        // were reparented to trunk above.
        let trunk_children: Vec<String> = branches
            .values()
            .filter(|b| b.parent.as_ref() == Some(&trunk))
            .map(|b| b.name.clone())
            .collect();

        // Add trunk as a root
        branches.insert(
            trunk.clone(),
            StackBranch {
                name: trunk.clone(),
                parent: None,
                parent_revision: None,
                children: trunk_children,
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );

        Ok(Self { branches, trunk })
    }

    /// Get the ancestors of a branch (up to trunk)
    pub fn ancestors(&self, branch: &str) -> Vec<String> {
        let mut result = Vec::new();
        let mut current = branch.to_string();
        let mut visited = HashSet::from([current.clone()]);

        while let Some(b) = self.branches.get(&current) {
            if let Some(parent) = &b.parent {
                if !visited.insert(parent.clone()) {
                    break;
                }
                result.push(parent.clone());
                current = parent.clone();
            } else {
                break;
            }
        }

        result
    }

    /// Get all descendants of a branch
    pub fn descendants(&self, branch: &str) -> Vec<String> {
        let mut result = Vec::new();
        let mut to_visit = vec![branch.to_string()];
        let mut visited = HashSet::from([branch.to_string()]);

        while let Some(current) = to_visit.pop() {
            if let Some(b) = self.branches.get(&current) {
                for child in &b.children {
                    if !visited.insert(child.clone()) {
                        continue;
                    }
                    result.push(child.clone());
                    to_visit.push(child.clone());
                }
            }
        }

        result
    }

    /// Get the current stack (ancestors + current + descendants)
    pub fn current_stack(&self, branch: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        let mut ancestors = self.ancestors(branch);
        ancestors.reverse();

        for name in ancestors {
            if seen.insert(name.clone()) {
                result.push(name);
            }
        }

        if seen.insert(branch.to_string()) {
            result.push(branch.to_string());
        }

        for name in self.descendants(branch) {
            if seen.insert(name.clone()) {
                result.push(name);
            }
        }

        result
    }

    /// Get branches that need restacking
    pub fn needs_restack(&self) -> Vec<String> {
        self.branches
            .values()
            .filter(|b| b.needs_restack)
            .map(|b| b.name.clone())
            .collect()
    }

    /// Get siblings of a branch (other branches with the same parent)
    #[allow(dead_code)] // Useful utility for future features
    pub fn get_siblings(&self, branch: &str) -> Vec<String> {
        let branch_info = match self.branches.get(branch) {
            Some(b) => b,
            None => return vec![branch.to_string()],
        };

        let parent = match &branch_info.parent {
            Some(p) => p,
            None => return vec![branch.to_string()], // trunk has no siblings
        };

        // Get all children of the parent (including the branch itself)
        let parent_info = match self.branches.get(parent) {
            Some(p) => p,
            None => {
                // Parent not in stack - find other branches with same parent
                let mut siblings: Vec<String> = self
                    .branches
                    .values()
                    .filter(|b| b.parent.as_ref() == Some(&parent.to_string()))
                    .map(|b| b.name.clone())
                    .collect();
                siblings.sort();
                return siblings;
            }
        };

        let mut siblings = parent_info.children.clone();
        siblings.sort();
        siblings
    }

    /// Get direct children of a branch
    pub fn children(&self, branch: &str) -> Vec<String> {
        self.branches
            .get(branch)
            .map(|b| b.children.clone())
            .unwrap_or_default()
    }
}

/// Facts read straight from branch metadata, gathered in a single pass over
/// tracked branches (trunk excluded).
#[derive(Debug, Clone, Default)]
pub struct TrackedFacts {
    pub frozen: HashSet<String>,
    pub missing_parent: HashMap<String, String>,
    pub imported: HashSet<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_stack() -> Stack {
        // Creates a stack structure:
        // main (trunk)
        //  ├── feature-a
        //  │   └── feature-a-1
        //  │       └── feature-a-2
        //  └── feature-b
        let mut branches = HashMap::new();

        branches.insert(
            "main".to_string(),
            StackBranch {
                name: "main".to_string(),
                parent: None,
                parent_revision: None,
                children: vec!["feature-a".to_string(), "feature-b".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );

        branches.insert(
            "feature-a".to_string(),
            StackBranch {
                name: "feature-a".to_string(),
                parent: Some("main".to_string()),
                parent_revision: Some("sha-main-0".to_string()),
                children: vec!["feature-a-1".to_string()],
                needs_restack: false,
                pr_number: Some(1),
                pr_state: Some("OPEN".to_string()),
                pr_is_draft: Some(false),
            },
        );

        branches.insert(
            "feature-a-1".to_string(),
            StackBranch {
                name: "feature-a-1".to_string(),
                parent: Some("feature-a".to_string()),
                parent_revision: Some("sha-feature-a-0".to_string()),
                children: vec!["feature-a-2".to_string()],
                needs_restack: true,
                pr_number: Some(2),
                pr_state: Some("OPEN".to_string()),
                pr_is_draft: Some(true),
            },
        );

        branches.insert(
            "feature-a-2".to_string(),
            StackBranch {
                name: "feature-a-2".to_string(),
                parent: Some("feature-a-1".to_string()),
                parent_revision: Some("sha-feature-a-1-0".to_string()),
                children: vec![],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );

        branches.insert(
            "feature-b".to_string(),
            StackBranch {
                name: "feature-b".to_string(),
                parent: Some("main".to_string()),
                parent_revision: Some("sha-main-0".to_string()),
                children: vec![],
                needs_restack: true,
                pr_number: Some(3),
                pr_state: Some("MERGED".to_string()),
                pr_is_draft: None,
            },
        );

        Stack {
            branches,
            trunk: "main".to_string(),
        }
    }

    #[test]
    fn test_ancestors_from_leaf() {
        let stack = create_test_stack();
        let ancestors = stack.ancestors("feature-a-2");
        assert_eq!(ancestors, vec!["feature-a-1", "feature-a", "main"]);
    }

    #[test]
    fn test_ancestors_from_middle() {
        let stack = create_test_stack();
        let ancestors = stack.ancestors("feature-a-1");
        assert_eq!(ancestors, vec!["feature-a", "main"]);
    }

    #[test]
    fn test_ancestors_from_first_level() {
        let stack = create_test_stack();
        let ancestors = stack.ancestors("feature-a");
        assert_eq!(ancestors, vec!["main"]);
    }

    #[test]
    fn test_ancestors_from_trunk() {
        let stack = create_test_stack();
        let ancestors = stack.ancestors("main");
        assert!(ancestors.is_empty());
    }

    #[test]
    fn test_ancestors_nonexistent() {
        let stack = create_test_stack();
        let ancestors = stack.ancestors("nonexistent");
        assert!(ancestors.is_empty());
    }

    #[test]
    fn test_descendants_from_trunk() {
        let stack = create_test_stack();
        let mut descendants = stack.descendants("main");
        descendants.sort();
        assert_eq!(
            descendants,
            vec!["feature-a", "feature-a-1", "feature-a-2", "feature-b"]
        );
    }

    #[test]
    fn test_descendants_from_middle() {
        let stack = create_test_stack();
        let mut descendants = stack.descendants("feature-a");
        descendants.sort();
        assert_eq!(descendants, vec!["feature-a-1", "feature-a-2"]);
    }

    #[test]
    fn test_descendants_from_leaf() {
        let stack = create_test_stack();
        let descendants = stack.descendants("feature-a-2");
        assert!(descendants.is_empty());
    }

    #[test]
    fn test_descendants_from_branch_with_no_children() {
        let stack = create_test_stack();
        let descendants = stack.descendants("feature-b");
        assert!(descendants.is_empty());
    }

    #[test]
    fn test_current_stack_from_leaf() {
        let stack = create_test_stack();
        let current = stack.current_stack("feature-a-2");
        assert_eq!(
            current,
            vec!["main", "feature-a", "feature-a-1", "feature-a-2"]
        );
    }

    #[test]
    fn test_current_stack_from_middle() {
        let stack = create_test_stack();
        let current = stack.current_stack("feature-a-1");
        assert_eq!(
            current,
            vec!["main", "feature-a", "feature-a-1", "feature-a-2"]
        );
    }

    #[test]
    fn test_current_stack_from_first_level() {
        let stack = create_test_stack();
        let current = stack.current_stack("feature-b");
        assert_eq!(current, vec!["main", "feature-b"]);
    }

    #[test]
    fn test_ancestors_breaks_parent_cycles() {
        let mut branches = HashMap::new();
        branches.insert(
            "main".to_string(),
            StackBranch {
                name: "main".to_string(),
                parent: None,
                parent_revision: None,
                children: vec![],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );
        branches.insert(
            "a".to_string(),
            StackBranch {
                name: "a".to_string(),
                parent: Some("b".to_string()),
                parent_revision: None,
                children: vec!["b".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );
        branches.insert(
            "b".to_string(),
            StackBranch {
                name: "b".to_string(),
                parent: Some("a".to_string()),
                parent_revision: None,
                children: vec!["a".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );

        let stack = Stack {
            branches,
            trunk: "main".to_string(),
        };

        assert_eq!(stack.ancestors("a"), vec!["b"]);
        assert_eq!(stack.current_stack("a"), vec!["b", "a"]);
    }

    #[test]
    fn test_descendants_breaks_child_cycles() {
        let mut branches = HashMap::new();
        branches.insert(
            "main".to_string(),
            StackBranch {
                name: "main".to_string(),
                parent: None,
                parent_revision: None,
                children: vec!["a".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );
        branches.insert(
            "a".to_string(),
            StackBranch {
                name: "a".to_string(),
                parent: Some("main".to_string()),
                parent_revision: None,
                children: vec!["b".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );
        branches.insert(
            "b".to_string(),
            StackBranch {
                name: "b".to_string(),
                parent: Some("a".to_string()),
                parent_revision: None,
                children: vec!["a".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );

        let stack = Stack {
            branches,
            trunk: "main".to_string(),
        };

        assert_eq!(stack.descendants("a"), vec!["b"]);
    }

    #[test]
    fn test_needs_restack() {
        let stack = create_test_stack();
        let mut needs = stack.needs_restack();
        needs.sort();
        assert_eq!(needs, vec!["feature-a-1", "feature-b"]);
    }

    #[test]
    fn test_get_siblings_with_one_sibling() {
        let stack = create_test_stack();
        let siblings = stack.get_siblings("feature-a");
        assert!(siblings.contains(&"feature-a".to_string()));
        assert!(siblings.contains(&"feature-b".to_string()));
        assert_eq!(siblings.len(), 2);
    }

    #[test]
    fn test_get_siblings_only_child() {
        let stack = create_test_stack();
        let siblings = stack.get_siblings("feature-a-1");
        assert_eq!(siblings, vec!["feature-a-1"]);
    }

    #[test]
    fn test_get_siblings_trunk() {
        let stack = create_test_stack();
        let siblings = stack.get_siblings("main");
        assert_eq!(siblings, vec!["main"]);
    }

    #[test]
    fn test_get_siblings_nonexistent() {
        let stack = create_test_stack();
        let siblings = stack.get_siblings("nonexistent");
        assert_eq!(siblings, vec!["nonexistent"]);
    }

    #[test]
    fn test_stack_branch_clone() {
        let branch = StackBranch {
            name: "test".to_string(),
            parent: Some("parent".to_string()),
            parent_revision: Some("abc123".to_string()),
            children: vec!["child".to_string()],
            needs_restack: true,
            pr_number: Some(42),
            pr_state: Some("OPEN".to_string()),
            pr_is_draft: Some(false),
        };
        let cloned = branch.clone();
        assert_eq!(cloned.name, branch.name);
        assert_eq!(cloned.pr_number, branch.pr_number);
    }

    #[test]
    fn test_stack_branch_debug() {
        let branch = StackBranch {
            name: "test".to_string(),
            parent: None,
            parent_revision: None,
            children: vec![],
            needs_restack: false,
            pr_number: None,
            pr_state: None,
            pr_is_draft: None,
        };
        let debug_str = format!("{:?}", branch);
        assert!(debug_str.contains("test"));
    }
}
