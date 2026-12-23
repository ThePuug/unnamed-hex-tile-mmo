-- An account marked an admin's, or one no longer, is told as a setting
-- changed is, whoever marks it, so a running server follows. A claim of an
-- account, which every player entering makes, touches no mark and tells
-- nothing.
CREATE TRIGGER told AFTER UPDATE OF admin ON account FOR EACH STATEMENT EXECUTE FUNCTION setting_told();
