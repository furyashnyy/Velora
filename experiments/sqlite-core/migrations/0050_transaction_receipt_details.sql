-- Preserve the immutable journal and legacy receipts. A card number is never
-- copied here: snapshot only the last four entered/chosen digits when settling.
CREATE TABLE card_transfer_masks(
    receipt_id TEXT PRIMARY KEY NOT NULL REFERENCES card_transfer_receipts(id),
    sender_last_four TEXT NOT NULL CHECK(length(sender_last_four)=4 AND sender_last_four NOT GLOB '*[^0-9]*'),
    recipient_last_four TEXT NOT NULL CHECK(length(recipient_last_four)=4 AND recipient_last_four NOT GLOB '*[^0-9]*')
) STRICT;
CREATE TRIGGER card_transfer_masks_quote_guard BEFORE INSERT ON card_transfer_masks BEGIN
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM card_transfer_receipts r JOIN card_transfer_quotes q ON q.id=r.quote_id AND q.actor=r.actor
   AND q.from_id=r.from_id AND q.destination_account=r.to_id AND q.amount=r.amount
  JOIN virtual_card_numbers sender ON sender.card_id=q.route_card
  JOIN virtual_card_numbers recipient ON recipient.card_id=q.destination_card
  WHERE r.id=NEW.receipt_id AND substr(sender.number,-4)=NEW.sender_last_four
   AND substr(recipient.number,-4)=NEW.recipient_last_four
 ) THEN RAISE(ABORT,'invalid card transfer mask') END;
END;
CREATE TRIGGER card_transfer_masks_no_update BEFORE UPDATE ON card_transfer_masks BEGIN
 SELECT RAISE(ABORT,'immutable transfer mask');
END;
CREATE TRIGGER card_transfer_masks_no_delete BEFORE DELETE ON card_transfer_masks BEGIN
 SELECT RAISE(ABORT,'immutable transfer mask');
END;

-- Supply the existing journal correlation to read models without rejoining
-- the ledger once per transaction. This does not add it to any API projection.
DROP VIEW owned_postings;
CREATE VIEW owned_postings AS
 SELECT a.owner_id AS user_id,j.id AS journal_id,a.id AS account_id,a.book AS bank,
        j.event_type,j.currency,p.amount,j.created_at,j.correlation
 FROM postings p JOIN accounts a ON a.id=p.account_id JOIN journal j ON j.id=p.journal_id
 WHERE a.owner_id IS NOT NULL;
