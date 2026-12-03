-- Rename only the original display labels. Currency codes and institution IDs
-- are stable, as are custom currencies and any manually changed labels.
UPDATE currencies SET name='Велора' WHERE code='SIM:VLR' AND name='Велор';
UPDATE currencies SET name='Назар' WHERE code='SIM:NVA' AND name='Новара';

UPDATE institutions SET name='Центральный банк Велоры'
 WHERE id='cb-vlr' AND kind='central_bank' AND currency='SIM:VLR' AND name='Монетарный институт Велора';
UPDATE institutions SET name='Центральный банк Назара'
 WHERE id='cb-nva' AND kind='central_bank' AND currency='SIM:NVA' AND name='Монетарный институт Новары';
UPDATE institutions SET name='Центральный банк Элиона'
 WHERE id='cb-eln' AND kind='central_bank' AND currency='SIM:ELN' AND name='Монетарный институт Элиона';
UPDATE institutions SET name='Казначейство Велоры'
 WHERE id='treasury-vlr' AND kind='treasury' AND currency='SIM:VLR' AND name='Казначейство Велора';
UPDATE institutions SET name='Казначейство Назара'
 WHERE id='treasury-nva' AND kind='treasury' AND currency='SIM:NVA' AND name='Казначейство Новары';
