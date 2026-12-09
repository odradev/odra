### Fixed
- Livenet: waiting for a transaction no longer hangs when the event stream goes silent. It hung up to the
  transaction's TTL, two hours for one waiting for multisig signatures. Next to the stream, the client now asks
  the node every 10 seconds (`info_get_transaction`) whether the transaction was executed. A stream that ends,
  fails or delivers nothing for a minute is reopened from its last event (`start_from`), with a growing delay,
  and given up after five tries. When the node's answer comes first, the stream gets five more seconds to deliver
  the event with the transaction's messages. Without that event, the native events are not read, and a warning
  says so if the transaction emitted any.
