// Gera vetores do Signal (1:1 e Sender Keys) com go.mau.fi/libsignal v0.2.3,
// a biblioteca usada pelo whatsmeow. A aleatoriedade vem de um fluxo
// determinístico (SHA-256 em modo contador) e cada sorteio é registrado.
// Copiar para libsignal/tests e rodar: go test ./tests -run TestFerruxSignal -v
package tests

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"testing"

	"go.mau.fi/libsignal/ecc"
	"go.mau.fi/libsignal/groups"
	"go.mau.fi/libsignal/keys/identity"
	"go.mau.fi/libsignal/keys/prekey"
	"go.mau.fi/libsignal/protocol"
	"go.mau.fi/libsignal/serialize"
	"go.mau.fi/libsignal/session"
	"go.mau.fi/libsignal/state/record"
	"go.mau.fi/libsignal/util/optional"
)

type detReader struct {
	counter uint64
	buf     []byte
	log     []byte
}

func (r *detReader) Read(p []byte) (int, error) {
	for len(r.buf) < len(p) {
		var c [8]byte
		binary.BigEndian.PutUint64(c[:], r.counter)
		r.counter++
		h := sha256.Sum256(append([]byte("ferrux-signal-rng"), c[:]...))
		r.buf = append(r.buf, h[:]...)
	}
	n := copy(p, r.buf)
	r.buf = r.buf[n:]
	r.log = append(r.log, p[:n]...)
	return n, nil
}

// take devolve e zera o que foi sorteado desde a última chamada.
func (r *detReader) take() []byte {
	out := r.log
	r.log = nil
	return out
}

func seedKey(name string) *ecc.ECKeyPair {
	h := sha256.Sum256([]byte("ferrux-signal-" + name))
	return ecc.CreateKeyPair(h[:])
}

func priv(k ecc.ECPrivateKeyable) []byte { b := k.Serialize(); return b[:] }

func out(name string, b []byte) { fmt.Printf("%s\t%s\n", name, hex.EncodeToString(b)) }

func fixedUser(name string, deviceID, regID uint32, s *serialize.Serializer) *user {
	u := &user{name: name, deviceID: deviceID, registrationID: regID}
	idk := seedKey(name + "-identity")
	u.identityKeyPair = identity.NewKeyPair(identity.NewKey(idk.PublicKey()), idk.PrivateKey())
	u.sessionStore = NewInMemorySession(s)
	u.preKeyStore = NewInMemoryPreKey()
	u.signedPreKeyStore = NewInMemorySignedPreKey()
	u.identityStore = NewInMemoryIdentityKey(u.identityKeyPair, regID)
	u.senderKeyStore = NewInMemorySenderKey()
	u.address = protocol.NewSignalAddress(name, deviceID)
	u.buildGroupSession(s)
	return u
}

func TestFerruxSignal(t *testing.T) {
	ctx := context.Background()
	rng := &detReader{}
	rand.Reader = rng
	s := newSerializer()
	must := func(err error) {
		if err != nil {
			t.Fatal(err)
		}
	}

	alice := fixedUser("alice", 1, 1111, s)
	bob := fixedUser("bob", 1, 2222, s)
	alice.buildSession(bob.address, s)
	bob.buildSession(alice.address, s)
	out("alice_identity_private", priv(alice.identityKeyPair.PrivateKey()))
	out("bob_identity_private", priv(bob.identityKeyPair.PrivateKey()))
	out("alice_identity_public", alice.identityKeyPair.PublicKey().Serialize())
	out("bob_identity_public", bob.identityKeyPair.PublicKey().Serialize())

	spk := seedKey("bob-signed-prekey")
	opk := seedKey("bob-prekey")
	rng.take()
	sig := ecc.CalculateSignature(bob.identityKeyPair.PrivateKey(), spk.PublicKey().Serialize())
	out("bob_spk_sig_random", rng.take())
	out("bob_spk_private", priv(spk.PrivateKey()))
	out("bob_spk_public", spk.PublicKey().Serialize())
	out("bob_spk_signature", sig[:])
	out("bob_opk_private", priv(opk.PrivateKey()))
	const spkID, opkID = 7, 31
	must(bob.signedPreKeyStore.StoreSignedPreKey(ctx, spkID, record.NewSignedPreKey(spkID, 0, spk, sig, s.SignedPreKeyRecord)))
	must(bob.preKeyStore.StorePreKey(ctx, opkID, record.NewPreKey(opkID, opk, s.PreKeyRecord)))

	bundle := prekey.NewBundle(2222, 1, optional.NewOptionalUint32(opkID), spkID,
		opk.PublicKey(), spk.PublicKey(), sig, bob.identityKeyPair.PublicKey())
	must(alice.sessionBuilder.ProcessBundle(ctx, bundle))
	out("alice_process_bundle_random", rng.take())

	aliceCipher := session.NewCipher(alice.sessionBuilder, bob.address)
	bobCipher := session.NewCipher(bob.sessionBuilder, alice.address)
	enc := func(c *session.Cipher, label, text string) []byte {
		m, err := c.Encrypt(ctx, []byte(text))
		must(err)
		out(label+"_plain", []byte(text))
		out(label+"_type", []byte{byte(m.Type())})
		out(label, m.Serialize())
		return m.Serialize()
	}
	decPre := func(raw []byte, label string) {
		m, err := protocol.NewPreKeySignalMessageFromBytes(raw, s.PreKeySignalMessage, s.SignalMessage)
		must(err)
		_, err = bobCipher.DecryptMessage(ctx, m)
		must(err)
		out(label+"_random", rng.take())
	}
	dec := func(c *session.Cipher, raw []byte, label string) {
		m, err := protocol.NewSignalMessageFromBytes(raw, s.SignalMessage)
		must(err)
		_, err = c.Decrypt(ctx, m)
		must(err)
		out(label+"_random", rng.take())
	}

	m1 := enc(aliceCipher, "a2b_1", "ola, bob")
	m2 := enc(aliceCipher, "a2b_2", "segunda mensagem")
	decPre(m1, "bob_dec_1")
	decPre(m2, "bob_dec_2")
	r1 := enc(bobCipher, "b2a_1", "oi, alice")
	dec(aliceCipher, r1, "alice_dec_1")
	m3 := enc(aliceCipher, "a2b_3", "depois do ratchet")
	m4 := enc(aliceCipher, "a2b_4", "quarta")
	m5 := enc(aliceCipher, "a2b_5", "quinta chega antes")
	dec(bobCipher, m5, "bob_dec_5")
	dec(bobCipher, m3, "bob_dec_3")
	dec(bobCipher, m4, "bob_dec_4")

	// Sender Keys: Alice cria a chave do grupo e Bob recebe a distribuição.
	name := protocol.NewSenderKeyName("120363000000000000@g.us", alice.address)
	skdm, err := alice.groupBuilder.Create(ctx, name)
	must(err)
	out("group_create_random", rng.take())
	out("group_skdm", skdm.Serialize())
	gc := groups.NewGroupCipher(alice.groupBuilder, name, alice.senderKeyStore)
	for i, text := range []string{"ola, grupo", "segunda no grupo", "terceira no grupo"} {
		m, err := gc.Encrypt(ctx, []byte(text))
		must(err)
		label := fmt.Sprintf("group_msg_%d", i+1)
		out(label+"_sig_random", rng.take())
		out(label+"_plain", []byte(text))
		out(label, m.SignedSerialize())
	}
	st, err := alice.senderKeyStore.LoadSenderKey(ctx, name)
	must(err)
	state, err := st.SenderKeyState()
	must(err)
	out("group_signing_private", priv(state.SigningKey().PrivateKey()))
}
