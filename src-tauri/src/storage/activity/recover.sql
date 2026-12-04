UPDATE operation_journal SET state='needs_review',error_kind='AppInterrupted' WHERE state='running'
