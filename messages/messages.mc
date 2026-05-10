;// wsm Windows Event Log message catalogue.
;//
;// Compiled by mc.exe at build time; the resulting `messages.rc` is fed
;// to embed-resource and linked into wsm.exe. The `wsm` Event Log source
;// (registered at install time under
;//   HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\wsm)
;// has EventMessageFile pointing at wsm.exe, so Event Viewer resolves
;// these IDs to their localized message templates here.
;//
;// All three IDs take a single string parameter (%1) holding the
;// human-readable, tracing-formatted log line. The level / severity is
;// encoded in the ID:
;//   1 - WSM_EVENT_INFO   (Informational)
;//   2 - WSM_EVENT_WARN   (Warning)
;//   3 - WSM_EVENT_ERROR  (Error)

LanguageNames=(English=0x409:MSG00409)

MessageIdTypedef=DWORD

MessageId=1
SymbolicName=WSM_EVENT_INFO
Severity=Informational
Facility=Application
Language=English
%1
.

MessageId=2
SymbolicName=WSM_EVENT_WARN
Severity=Warning
Facility=Application
Language=English
%1
.

MessageId=3
SymbolicName=WSM_EVENT_ERROR
Severity=Error
Facility=Application
Language=English
%1
.
