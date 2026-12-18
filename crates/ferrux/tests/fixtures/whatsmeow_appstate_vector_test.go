// Gera tests/fixtures/whatsmeow_appstate.tsv com as funções do pacote
// appstate do whatsmeow (expandAppStateKeys, generateContentMAC, updateHash,
// generateSnapshotMAC, generatePatchMAC), chave e IVs fixos.
// Copiar para whatsmeow/appstate e rodar: FERRUX_OUT=<arq> go test -run TestFerruxAppState .
package appstate

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"testing"

	"go.mau.fi/whatsmeow/proto/waServerSync"
	"go.mau.fi/whatsmeow/proto/waSyncAction"
	"go.mau.fi/whatsmeow/util/cbcutil"
	"google.golang.org/protobuf/proto"
)

func TestFerruxAppState(t *testing.T) {
	const name = WAPatchRegularHigh
	const jid = "5511900000002@s.whatsapp.net"
	keyID := []byte{0, 0, 0, 0x2A}
	keyData := bytes.Repeat([]byte{0x33}, 32)
	keys := expandAppStateKeys(keyData)
	ts := proto.Int64(1800000000000)
	mk := func(op waServerSync.SyncdMutation_SyncdOperation, index []string, value *waSyncAction.SyncActionValue, ivByte byte) *waServerSync.SyncdMutation {
		indexBytes, _ := json.Marshal(index)
		value.Timestamp = ts
		content, err := proto.MarshalOptions{Deterministic: true}.Marshal(&waSyncAction.SyncActionData{Index: indexBytes, Value: value, Padding: []byte{}, Version: proto.Int32(2)})
		if err != nil {
			t.Fatal(err)
		}
		iv := bytes.Repeat([]byte{ivByte}, 16)
		ct, err := cbcutil.Encrypt(keys.ValueEncryption, iv, content)
		if err != nil {
			t.Fatal(err)
		}
		enc := append(append([]byte{}, iv...), ct...)
		valueMAC := generateContentMAC(op, enc, keyID, keys.ValueMAC)
		return &waServerSync.SyncdMutation{Operation: op.Enum(), Record: &waServerSync.SyncdRecord{
			Index: &waServerSync.SyncdIndex{Blob: concatAndHMAC(sha256.New, keys.Index, indexBytes)},
			Value: &waServerSync.SyncdValue{Blob: append(enc, valueMAC...)},
			KeyID: &waServerSync.KeyId{ID: keyID},
		}}
	}
	mute := mk(waServerSync.SyncdMutation_SET, []string{"mute", jid}, &waSyncAction.SyncActionValue{MuteAction: &waSyncAction.MuteAction{Muted: proto.Bool(true), MuteEndTimestamp: proto.Int64(1800003600000)}}, 1)
	pin := mk(waServerSync.SyncdMutation_SET, []string{"pin_v1", jid}, &waSyncAction.SyncActionValue{PinAction: &waSyncAction.PinAction{Pinned: proto.Bool(true)}}, 2)

	hs := HashState{Version: 1}
	if _, err := hs.updateHash([]*waServerSync.SyncdMutation{mute, pin}, func([]byte, int) ([]byte, error) { return nil, nil }); err != nil {
		t.Fatal(err)
	}
	snapshot := &waServerSync.SyncdSnapshot{
		Version: &waServerSync.SyncdVersion{Version: proto.Uint64(1)},
		Records: []*waServerSync.SyncdRecord{mute.Record, pin.Record},
		Mac:     hs.generateSnapshotMAC(name, keys.SnapshotMAC),
		KeyID:   &waServerSync.KeyId{ID: keyID},
	}
	hashAfterSnapshot := hs.Hash

	unpin := mk(waServerSync.SyncdMutation_REMOVE, []string{"pin_v1", jid}, &waSyncAction.SyncActionValue{PinAction: &waSyncAction.PinAction{Pinned: proto.Bool(false)}}, 3)
	read := mk(waServerSync.SyncdMutation_SET, []string{"markChatAsRead", jid}, &waSyncAction.SyncActionValue{MarkChatAsReadAction: &waSyncAction.MarkChatAsReadAction{Read: proto.Bool(true)}}, 4)
	prev := map[string][]byte{}
	for _, m := range []*waServerSync.SyncdMutation{mute, pin} {
		v := m.Record.Value.Blob
		prev[string(m.Record.Index.Blob)] = v[len(v)-32:]
	}
	muts := []*waServerSync.SyncdMutation{unpin, read}
	if _, err := hs.updateHash(muts, func(indexMAC []byte, _ int) ([]byte, error) { return prev[string(indexMAC)], nil }); err != nil {
		t.Fatal(err)
	}
	hs.Version = 2
	outgoing := &waServerSync.SyncdPatch{SnapshotMAC: hs.generateSnapshotMAC(name, keys.SnapshotMAC), KeyID: &waServerSync.KeyId{ID: keyID}, Mutations: muts}
	outgoing.PatchMAC = generatePatchMAC(outgoing, name, keys.PatchMAC, 2)
	incoming := proto.Clone(outgoing).(*waServerSync.SyncdPatch)
	incoming.Version = &waServerSync.SyncdVersion{Version: proto.Uint64(2)}

	m := func(p proto.Message) string {
		b, err := proto.MarshalOptions{Deterministic: true}.Marshal(p)
		if err != nil {
			t.Fatal(err)
		}
		return hex.EncodeToString(b)
	}
	out := fmt.Sprintf("key_id\t%x\nkey_data\t%x\nsnapshot\t%s\nhash_snapshot\t%x\npatch\t%s\npatch_outgoing\t%s\nhash_patch\t%x\n",
		keyID, keyData, m(snapshot), hashAfterSnapshot, m(incoming), m(outgoing), hs.Hash)
	if err := os.WriteFile(os.Getenv("FERRUX_OUT"), []byte(out), 0o644); err != nil {
		t.Fatal(err)
	}
}
