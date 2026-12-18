// Gera vetores do código de pareamento com o código do whatsmeow
// (generateCompanionEphemeralKey e handleCodePairNotification). A aleatoriedade
// é determinística e registrada. O lado do celular é simulado com a mesma
// construção (PBKDF2 + AES-CTR). Rodar na raiz do whatsmeow:
// go test -run TestFerruxPairCode -v .
package whatsmeow

import (
	"golang.org/x/crypto/curve25519"
	"context"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"crypto/sha256"
	"testing"

	"golang.org/x/crypto/pbkdf2"

	waBinary "go.mau.fi/whatsmeow/binary"
	"go.mau.fi/whatsmeow/store"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/util/hkdfutil"
)

func TestFerruxPairCode(t *testing.T) {
	rng := &ferruxRand{}
	rand.Reader = rng

	ephemeral, wrapped, code := generateCompanionEphemeralKey()
	ferruxPairOut("companion_hello_random", rng.take())
	ferruxPairOut("companion_ephemeral_private", ephemeral.Priv[:])
	ferruxPairOut("companion_wrapped_ephemeral", wrapped)
	ferruxPairOut("linking_code", []byte(code))

	// Celular: embrulha a própria chave efêmera com o mesmo código.
	primary := ferruxPairKey("primary-ephemeral")
	primaryIdentity := ferruxPairKey("primary-identity")
	salt := sha256.Sum256([]byte("primary-salt"))
	iv := sha256.Sum256([]byte("primary-iv"))
	key := pbkdf2.Key([]byte(code), salt[:], 2<<16, 32, sha256.New)
	block, _ := aes.NewCipher(key)
	enc := make([]byte, 32)
	cipher.NewCTR(block, iv[:16]).XORKeyStream(enc, primary.Pub[:])
	primaryWrapped := append(append(salt[:], iv[:16]...), enc...)
	ferruxPairOut("primary_wrapped_ephemeral", primaryWrapped)
	ferruxPairOut("primary_identity_public", primaryIdentity.Pub[:])

	identity := ferruxPairKey("identity")
	cli := &Client{Store: &store.Device{IdentityKey: identity}, responseWaiters: map[string]chan<- *waBinary.Node{}}
	cli.phoneLinkingCache.Store(&phoneLinkingCache{jid: types.NewJID("5511999990000", types.DefaultUserServer), keyPair: ephemeral, linkingCode: code, pairingRef: "ref-sintetica"})
	node := waBinary.Node{Tag: "notification", Content: []waBinary.Node{{Tag: "link_code_companion_reg", Content: []waBinary.Node{
		{Tag: "link_code_pairing_ref", Content: []byte("ref-sintetica")},
		{Tag: "link_code_pairing_wrapped_primary_ephemeral_pub", Content: primaryWrapped},
		{Tag: "primary_identity_pub", Content: primaryIdentity.Pub[:]},
	}}}}
	rng.take()
	err := cli.handleCodePairNotification(context.Background(), &node)
	draws := rng.take()
	ferruxPairOut("companion_finish_random", draws)
	t.Logf("erro esperado sem conexão: %v", err)
	ferruxPairOut("adv_secret_from_code", cli.Store.AdvSecretKey)

	// Pacote de chaves recalculado com os mesmos sorteios (adv, sal, nonce).
	advRandom, bundleSalt, bundleNonce := draws[0:32], draws[32:64], draws[64:76]
	sharedSecret := mustX25519(t, ephemeral.Priv[:], primary.Pub[:])
	bundleKey := hkdfutil.SHA256(sharedSecret, bundleSalt, []byte("link_code_pairing_key_bundle_encryption_key"), 32)
	kb, _ := aes.NewCipher(bundleKey)
	gcm, _ := cipher.NewGCM(kb)
	plain := concatBytes(identity.Pub[:], primaryIdentity.Pub[:], advRandom)
	ferruxPairOut("wrapped_key_bundle", concatBytes(bundleSalt, bundleNonce, gcm.Seal(nil, bundleNonce, plain, nil)))
}

func mustX25519(t *testing.T, priv, pub []byte) []byte {
	out, err := curve25519.X25519(priv, pub)
	if err != nil {
		t.Fatal(err)
	}
	return out
}
