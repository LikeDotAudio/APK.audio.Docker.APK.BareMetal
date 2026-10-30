# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# Asserts that each file importer declares what it actually is.
#
# Owns: the STATUS constant on the four `oaFileImport*` importers, and the
# import-name contract between them and `src/lib.rs`.
#
# Why: the philosophy's §5 law — "a stub says so in a constant, not in prose,
# and a test asserts the constant." Before this test, `oaFileImportPDF` and
# `oaFileImportShow` imported Rust modules whose directories were named
# `XXXoa_*` and therefore outside the crate's module tree, so every call raised
# while `status()` returned the string "Running with Rust Engine". Nothing
# failed, because nothing looked.
#
# Must not: import the compiled `oaRustCore`. These assertions have to hold on a
# machine that has never run maturin, which is what makes them cheap enough to
# gate. The importers already degrade to STATUS == "unavailable" there.
#
# Runs from anywhere: `PYTHONPATH=$PWD python3 -m pytest -q TEST:runner:PYTHON`
# from NODE.BareMetal/SRC/Core (by hand -- the root `check.sh corepy` lane that
# ran it is retired), and `pytest` from this folder works too because
# the test puts Core (its parent) on sys.path itself before importing
# `importer_logging`, which lives there.

import importlib.util
import sys
import unittest
from pathlib import Path

_CORE = str(Path(__file__).resolve().parent.parent)
if _CORE not in sys.path:
    sys.path.insert(0, _CORE)

import importer_logging  # noqa: E402  (needs Core on sys.path, set just above)

# The importers are DATATYPE Softapps, at PODS/POD.THIN/Softapps/DATATYPE/. This
# read through `POD.THICK/APK:web:Frontend-Assets/SRC/APK:Softapps`, a folder that
# only ever held AUDIO.Sampler and is gone (PLAN-3374.01).
SOFTAPPS_DIR = Path(__file__).resolve().parents[5] / "POD.THIN" / "Softapps" / "DATATYPE"

def load_entry(rel_path):
    file_path = SOFTAPPS_DIR / rel_path
    spec = importlib.util.spec_from_file_location("Entry", file_path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

html_entry = load_entry("DATATYPE.wireless.IAS/IMPORT:file:HTML/Entry.py")
pdf_entry = load_entry("DATATYPE.wireless.PDF/IMPORT:file:PDF/Entry.py")
show_entry = load_entry("DATATYPE.wireless.SHUREwirelessWorkbench/IMPORT:file:SHOW/Entry.py")

IMPORTERS = {
    "DATATYPE.wireless.IAS": html_entry,
    "DATATYPE.wireless.PDF": pdf_entry,
    "DATATYPE.wireless.SHUREwirelessWorkbench": show_entry,
}

VALID_STATUS = {"live", "stub", "unavailable"}


class TestImporterStatus(unittest.TestCase):
    def test_every_importer_declares_a_known_status(self):
        """CHECK: STATUS is greppable and is one of the three words."""
        for name, module in IMPORTERS.items():
            with self.subTest(importer=name):
                self.assertIn(module.STATUS, VALID_STATUS)

    def test_status_function_reports_the_constant(self):
        """CHECK: status() may not claim more than STATUS does.

        The regression this guards: status() used to return the literal
        "Running with Rust Engine" on two handlers that could not run at all.
        """
        for name, module in IMPORTERS.items():
            with self.subTest(importer=name):
                self.assertEqual(module.status(), module.STATUS)

    def test_pdf_is_still_declared_a_stub(self):
        """CHECK: the PDF row parser is unwritten and says so.

        When you implement convert_soundbase_pdf_v1_to_markers, change STATUS to
        "live" and update this test in the same commit.
        """
        self.assertEqual(pdf_entry.STATUS, "stub")

    def test_stub_importer_refuses_rather_than_returning_no_rows(self):
        """CHECK: an unimplemented importer raises; it does not return no rows.

        DataMigration's lane comment: "a header with no field on the record
        renders as a blank column: no error, no log line, and it reads as a
        broken parser." Returning (headers, []) was exactly that.
        """
        with self.assertRaises((NotImplementedError, RuntimeError)):
            pdf_entry.convert_soundbase_pdf_v1_to_markers("nonexistent.pdf")

    def test_marker_headers_agree_across_importers(self):
        """CHECK: the four importers produce one header row, not four."""
        rows = {name: tuple(m.MARKER_HEADERS) for name, m in IMPORTERS.items()}
        self.assertEqual(len(set(rows.values())), 1, rows)

    def test_logging_backend_is_named(self):
        """CHECK: whether oaLogging resolved is recorded, not guessed."""
        self.assertIn(importer_logging.LOGGING_BACKEND, {"oaLogging", "none"})


if __name__ == "__main__":
    unittest.main()
