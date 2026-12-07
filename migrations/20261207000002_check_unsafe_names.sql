-- Names an older version imported may climb out of their directory, and
-- 20261206000001 turned inert `\` names into `/` ones that do: startup deletes
-- them, then this row, in one transaction, so a crash before it ends retries
CREATE TABLE unsafe_names_check (pending INTEGER NOT NULL);
INSERT INTO unsafe_names_check (pending) VALUES (1);
