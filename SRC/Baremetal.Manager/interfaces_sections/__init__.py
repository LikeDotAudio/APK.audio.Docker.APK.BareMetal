# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The interfaces report's sections, one module per report family (ROAD-3756).

interfaces_report.py is still the entry point (and the file WEB.OsApi loads by
path); it imports these and re-exports every name, so nothing that reads
`interfaces_report.<name>` changes. The order of REPORTS lives there.
"""
