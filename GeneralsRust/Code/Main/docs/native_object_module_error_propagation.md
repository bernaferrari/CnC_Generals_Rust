# Object module restore errors

The shipping world archive admits typed Object records through
`SnapshotBuilder::restore_from_snapshot`. It validates saved Object identities
and checks AI module ownership before replacing the receiving roster. The
`admission_lifetime_tests` suite exercises duplicate and missing AI ownership
through the archive decoder, checks that errors preserve the receiving world's
frame and Object generations, and restores a valid control record.

Direct Object transfer still has its own error checks. C++
`Common/System/Xfer.cpp::xferVersion` aborts on an unsupported version during
`GameLogic/Object/Object.cpp::xfer`. The Rust `Object::xfer_checked` result
carries the Object ID, module or helper tag, operation, and original detail.
It stops on a known helper or module failure and advances by the declared size
of an unknown row.

The six direct tests in `native_object_module_error_propagation` exercise the
real AIUpdateInterface wrapper, exact save/load/resave bytes, failure before the
next known module, tagged errors from module and helper transfers, and
continuation after an unknown row. Each case runs in a bounded child process.
