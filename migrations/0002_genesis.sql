INSERT INTO currencies(code,name) VALUES ('SIM:VLR','Велор'),('SIM:NVA','Новара'),('SIM:ELN','Элион');
INSERT INTO institutions VALUES ('cb-vlr','Монетарный институт Велора','central_bank','SIM:VLR'),('cb-nva','Монетарный институт Новары','central_bank','SIM:NVA'),('cb-eln','Монетарный институт Элиона','central_bank','SIM:ELN'),('velora','Velora Bank','commercial_bank','SIM:VLR'),('treasury-vlr','Казначейство Велора','treasury','SIM:VLR'),('treasury-nva','Казначейство Новары','treasury','SIM:NVA'),('treasury-eln','Казначейство Элиона','treasury','SIM:ELN');
INSERT INTO settings VALUES ('starter_grant_minor',100000);
-- Central bank issues reserve liabilities backed by its genesis equity debit;
-- commercial bank receives a reserve asset and credits its grant fund.
INSERT INTO accounts(id,book,currency,kind) VALUES
 ('00000000-0000-4000-8000-000000000001','cb-vlr','SIM:VLR','equity'),
 ('00000000-0000-4000-8000-000000000002','cb-vlr','SIM:VLR','reserve_liability'),
 ('00000000-0000-4000-8000-000000000003','velora','SIM:VLR','reserve_asset'),
 ('00000000-0000-4000-8000-000000000004','velora','SIM:VLR','fund');
SELECT post_pair('00000000-0000-4000-8000-000000000011','cb-vlr','SIM:VLR','genesis','00000000-0000-4000-8000-000000000010',NULL,'00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000002',10000000000);
SELECT post_pair('00000000-0000-4000-8000-000000000012','velora','SIM:VLR','genesis','00000000-0000-4000-8000-000000000010',NULL,'00000000-0000-4000-8000-000000000003','00000000-0000-4000-8000-000000000004',10000000000);
