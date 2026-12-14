# Git/GH operation lifecycle — #71

Production Git/GH captures stdout and stderr concurrently with a 256 KiB cap per stream during reading and a 256 KiB combined cap before returning. Command timeouts remain 8 s for reads and 120 s for network actions. No raw child stderr or secrets are returned in capture errors. Dropping the child requests termination of that process, not its entire process tree. No operation is automatically retried.

The Git page ignores stale inspections and GitHub results, clears old mutation feedback when selecting another folder, locks folder selection during mutations, and provides an explicit action to ignore an in-progress GitHub read result. That action does not kill the native request. Interactive native cancellation and process-tree supervision remain open; an in-flight push may already have reached the remote, so cancellation must not imply rollback. No changes to Git mutation authorization or credentials.
