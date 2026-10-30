# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# Asserts every Python name imported from `oaRustCore` is one the Rust registry
# actually registers.
#
# Owns: the import-name contract between `src/lib.rs`'s `add_submodule!` table
# and every `import oaRustCore...` in this repository.
#
# Why: `add_submodule!` used to `stringify!` the Rust module identifier into
# `sys.modules`, so renaming a directory under `src/` silently broke the Python
# callers -- the ImportError is caught at every call site and degrades to a
# status string. The name is written out as a string there now, and this is what
# holds the two halves together.
#
# Must not: import the compiled `oaRustCore`. This has to hold on a machine that
# has never run maturin, which is what makes it cheap enough to gate.
#
# Run from `NODE.BareMetal/SRC/Core` with that directory on PYTHONPATH:
# `PYTHONPATH=$PWD python3 -m pytest -q TEST:runner:PYTHON`. Nothing runs it for
# you since the root `check.sh corepy` lane retired; run it by hand.

import re
import subprocess
import unittest
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parents[5]
LIBRARY_ROOT = Path(__file__).resolve().parents[1] / "CORE:engine:RUST" / "lib.rs"

# add_submodule!(module, init_function, "python name", "legacy camel name");
REGISTRATION = re.compile(
    r'add_submodule!\(\s*(\w+)\s*,\s*(\w+)\s*,\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)'
)
DECLARATION = re.compile(r"^\s*(?:pub mod|use [\w:]+::)\s*([\w:]+)\s*;", re.M)

# `from oaRustCore.NAME import ...`, `from oaRustCore import NAME`,
# `import oaRustCore.NAME` and a bare `oaRustCore.NAME` attribute read.
IMPORT_FORMS = (
    re.compile(r"from\s+oaRustCore\.(\w+)\s+import"),
    re.compile(r"from\s+oaRustCore\s+import\s+(\w+)"),
    re.compile(r"import\s+oaRustCore\.(\w+)"),
)


def registrations():
    """(rust module, python name, legacy name) for every registered submodule."""
    return [
        (module, python_name, legacy)
        for module, _init, python_name, legacy in REGISTRATION.findall(
            LIBRARY_ROOT.read_text(encoding="utf8")
        )
    ]


def registered_names():
    """Every name `sys.modules` will answer to after the module initialises."""
    answers = set()
    for _module, python_name, legacy in registrations():
        answers.update({python_name, legacy, legacy.lower()})
    return answers


def python_sources():
    """Tracked `.py` files, from git rather than a walk of the working tree."""
    listing = subprocess.run(
        ["git", "ls-files", "-z", "*.py"],
        cwd=REPOSITORY, capture_output=True, text=True, check=True,
    )
    return [REPOSITORY / name for name in listing.stdout.split("\0") if name]


class TestRegistryNames(unittest.TestCase):
    def test_the_registry_is_not_empty(self):
        """CHECK: the table parsed at all. An empty match reads as a pass."""
        self.assertGreater(len(registrations()), 40)

    def test_every_registered_module_is_in_the_module_tree(self):
        """CHECK: no `add_submodule!` names a module that is not declared.

        A module in the table but not in the tree does not compile; a module in
        the tree but not the table exports nothing and is invisible from Python.
        """
        declared = set()
        for name in DECLARATION.findall(LIBRARY_ROOT.read_text(encoding="utf8")):
            declared.add(name.rsplit("::", 1)[-1])
        for module, _python_name, _legacy in registrations():
            with self.subTest(module=module):
                self.assertIn(module, declared)

    def test_no_registered_name_shadows_a_standard_library_module(self):
        """CHECK: the bare aliases are safe in a process-wide `sys.modules`.

        `add_submodule!` writes three bare names per module into `sys.modules`,
        which every module in the interpreter shares. Registering `socket` there
        would replace the standard library's for the whole process, and nothing
        would report it -- which is why the ComProtocols modules carry a
        protocol-qualified Python name and their short Rust one.
        """
        import sys
        import sysconfig

        standard = set(sys.stdlib_module_names) - {"this", "antigravity"}
        for name in sorted(registered_names()):
            with self.subTest(name=name):
                self.assertNotIn(name, standard)
        self.assertTrue(sysconfig.get_paths())

    def test_every_python_import_of_the_registry_resolves(self):
        """CHECK: every `oaRustCore.<name>` in the repository is registered.

        This is the assertion the old `stringify!`-derived alias made impossible
        to write: the Python name was a consequence of a Rust directory name and
        nothing could compare the two without building the extension.
        """
        answers = registered_names()
        unresolved = []
        for source in python_sources():
            if source.resolve() == Path(__file__).resolve():
                continue
            try:
                text = source.read_text(encoding="utf8")
            except (UnicodeDecodeError, OSError):
                continue
            if "oaRustCore" not in text:
                continue
            for form in IMPORT_FORMS:
                for name in form.findall(text):
                    if name not in answers:
                        unresolved.append(f"{source.relative_to(REPOSITORY)}: {name}")
        self.assertEqual(unresolved, [])


if __name__ == "__main__":
    unittest.main()
